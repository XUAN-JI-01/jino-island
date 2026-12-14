use crate::{app, egui, module_off, open_path, smtc, App, Cmd, PollClock, Shell};
use std::path::Path;

#[cfg(windows)]
fn selected_ics(path: &Path) -> (String, String) {
    use std::{fs::File, io::Read};
    const MAX: u64 = 20 * 1024 * 1024;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let body = (|| {
        let input = File::open(path).ok()?;
        if input.metadata().ok()?.len() > MAX {
            return None;
        }
        let mut bytes = Vec::new();
        input.take(MAX + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 <= MAX).then(|| String::from_utf8_lossy(&bytes).into_owned())
    })()
    .unwrap_or_default();
    (name, body)
}

impl Shell {
    pub(crate) fn run_command(&mut self, ctx: &egui::Context, cmd: Cmd, locked: bool) {
        match cmd {
            Cmd::Focus => ctx.send_viewport_cmd(egui::ViewportCommand::Focus),
            Cmd::Copy(text) => {
                ctx.copy_text(text);
                self.app.say(daozai::tr!("已复制", "Copied"));
            }
            Cmd::Open(file) => {
                if let Err(error) = open_path(&file) {
                    self.app.say(error);
                }
            }
            Cmd::OpenUrl(address) => {
                if let Some(web) = daozai::mail::web_url(&address) {
                    if open_path(Path::new(&web)).is_err() {
                        self.app.say(daozai::tr!(
                            "无法打开默认浏览器，请检查 Windows 默认应用设置",
                            "Could not open the browser. Check the Windows default apps."
                        ));
                    }
                }
            }
            Cmd::Reveal(file) => {
                let mut command = std::process::Command::new("explorer.exe");
                command.arg(format!("/select,{}", file.display()));
                let _ = daozai::child_process::spawn(&mut command);
            }
            Cmd::RestartApp => {
                if !self.restart_app() {
                    self.app.say(daozai::tr!(
                        "无法重新启动Jino的小岛，请从托盘退出后手动打开",
                        "Could not restart Jino的小岛. Quit from the tray and reopen it."
                    ));
                }
            }
            Cmd::Media(move_to) => self.send_transport(ctx, move_to, None),
            Cmd::MusicVolume(change, player) => self.send_transport(ctx, change, Some(player)),
            Cmd::OpenMusicPlayer(player) => {
                if self.app.module_on(app::MUSIC_PAGE) && !smtc::focus_player(&player) {
                    self.app.say(daozai::tr!(
                        "播放器窗口当前不可用，可从任务栏打开",
                        "The player window is unavailable. Open it from the taskbar."
                    ));
                }
            }
            Cmd::MailSync => self.sync_mail(true),
            Cmd::MailTest(account, password) => {
                self.use_mail(|service| service.test(account, password))
            }
            Cmd::MailManage(request) => self.use_mail(|service| service.manage(request)),
            Cmd::CalendarSync => self.use_calendar(|service| service.sync_now()),
            Cmd::CalendarTest(account, password) => {
                self.use_calendar(|service| service.test(account, password))
            }
            Cmd::CalendarMonth(month) => {
                if let Some(service) = &self.accounts.calendar {
                    service.view_month(month);
                }
            }
            Cmd::CalendarForget => match daozai::calendar::forget_config() {
                Err(error) => self.app.say(error),
                Ok(()) => {
                    if let Some(old) = self.app.forget_calendar() {
                        daozai::calendar::secrets::delete(&old);
                    }
                    self.update_calendar_config(true, false);
                }
            },
            Cmd::QuotaRefresh => self.refresh_quotas_now(),
            Cmd::QuotaConnected => {
                self.accounts.quota_settings.take();
            }
            Cmd::WorkBuddyBindingChanged(id) => {
                self.accounts.quota.workbuddy_binding_changed(id, self.app.quota_config());
                self.accounts.quota_settings.take();
            }
            Cmd::DragFile(file) => {
                #[cfg(windows)]
                if let Err(err) = daozai::system::drag_file(&file) {
                    self.app.say(daozai::tr!("无法拖出文件：{}","Could not drag out the file: {}";err.code()));
                }
                ctx.input_mut(|input| input.pointer = Default::default());
            }
            Cmd::SetVolume(value) => {
                #[cfg(windows)]
                daozai::system::set_volume(value);
                self.volume_quiet = PollClock::now();
            }
            Cmd::ToggleMute => {
                #[cfg(windows)]
                daozai::system::toggle_mute();
                self.volume_quiet = PollClock::now();
            }
            #[cfg(windows)]
            Cmd::AddFiles
            | Cmd::CalendarImport
            | Cmd::QuotaChooseFile
            | Cmd::QuotaChooseProfile => self.select_file(cmd),
            #[cfg(windows)]
            Cmd::ToggleAutostart => self.toggle_autostart(false),
            #[cfg(windows)]
            Cmd::ViewMessenger(unread) => self.open_conversation(ctx, unread),
            #[cfg(windows)]
            Cmd::ShowShiftScene {
                options,
                occasion,
                reduced_motion,
            } => {
                if let Some(window) = self.native.as_ref().filter(|_| !locked) {
                    daozai::offwork_fireworks::start_for_window(
                        window.hwnd(),
                        occasion,
                        reduced_motion,
                        options,
                    );
                }
            }
            #[cfg(windows)]
            Cmd::Notify(title, body, sound) => {
                if sound == app::NotificationSound::Health {
                    daozai::tray::play_health_sound();
                }
                if let Some(tray) = &self.tray {
                    let preview = App::notification_body(&title, &body);
                    tray.notify(
                        App::notification_title(&title),
                        preview.as_ref(),
                        sound == app::NotificationSound::System,
                    );
                }
            }
            #[cfg(windows)]
            Cmd::RequestNotifications
            | Cmd::RequestQqNotifications
            | Cmd::DisconnectNotifications => self.set_notification_access(ctx, cmd),
            #[cfg(not(windows))]
            _ => {}
        }
    }
    fn use_mail(&mut self, run: impl FnOnce(&daozai::mail::Service)) {
        if let Some(service) = &self.accounts.mail {
            run(service);
        } else {
            self.app.say(module_off());
        }
    }
    fn use_calendar(&mut self, run: impl FnOnce(&daozai::calendar::Service)) {
        if let Some(service) = &self.accounts.calendar {
            run(service);
        } else {
            self.app.say(module_off());
        }
    }
    fn send_transport(
        &mut self,
        ctx: &egui::Context,
        command: smtc::Transport,
        volume_player: Option<String>,
    ) {
        if !self.app.module_on(app::MUSIC_PAGE) {
            return;
        }
        let target = volume_player.clone().unwrap_or_else(|| self.app.displayed_music_source().to_owned());
        let submitted = self
            .media_backend(ctx)
            .ok_or(())
            .and_then(|worker| worker.submit(command, target));
        match (submitted, volume_player) {
            (Ok(Some(wait)), Some(source)) => self.music_volume_rx = Some((source, wait)),
            (Ok(Some(wait)), None) => {
                self.seek_rx = Some((
                    if matches!(command, smtc::Transport::Seek(_)) {
                        daozai::tr!(
                            "播放器未接受本次进度调整，可在播放器里重试",
                            "The player did not accept the seek request. Try it in the player."
                        )
                    } else {
                        daozai::tr!("网易云音乐未响应，请打开播放器后重试", "CloudMusic did not respond. Open the player and try again.")
                    },
                    wait,
                ))
            }
            (Err(_) | Ok(None), Some(_)) => self.app.say(daozai::tr!(
                "音乐应用音量暂不可调，请稍后重试",
                "Music app volume is unavailable. Try again shortly."
            )),
            (Err(_), None) => self.app.say(daozai::tr!(
                "播放器正在响应，请稍后重试",
                "The music app is busy. Try again shortly."
            )),
            (Ok(None), None) => {}
        }
    }
    #[cfg(windows)]
    fn select_file(&mut self, kind: Cmd) {
        use daozai::system::{pick_files, pick_files_for, pick_folder_for};
        match kind {
            Cmd::CalendarImport => {
                let text = daozai::tr!(
                    "选择要导入的日历文件（.ics）",
                    "Choose calendar files to import (.ics)"
                );
                match pick_files_for(text, true) {
                    Ok(files) if !files.is_empty() => {
                        let payload = files.iter().map(|f| selected_ics(f)).collect::<Vec<_>>();
                        let notice = self.app.import_ics(&payload);
                        self.app.say(notice);
                    }
                    Err(e) => self
                        .app
                        .say(daozai::tr!("无法选择文件：{}","Could not select files: {}";e.code())),
                    _ => {}
                }
            }
            Cmd::AddFiles => match pick_files() {
                Ok(files) if !files.is_empty() => {
                    self.app.on_drop(files);
                    self.app.show_page(app::SHELF_PAGE);
                }
                Err(e) => self
                    .app
                    .say(daozai::tr!("无法选择文件：{}","Could not select files: {}";e.code())),
                _ => {}
            },
            Cmd::QuotaChooseFile => {
                let title = daozai::tr!(
                    "选择 Claude 状态栏导出的 daozai-usage.json",
                    "Choose daozai-usage.json from the Claude status line"
                );
                match pick_files_for(title, false) {
                    Ok(paths) => {
                        if let Some(path) = paths.into_iter().next() {
                            self.app.quota_set_source(path);
                        }
                    }
                    Err(_) => self.app.say(daozai::tr!(
                        "无法打开文件选择窗口",
                        "Could not open the file picker"
                    )),
                }
            }
            Cmd::QuotaChooseProfile => {
                let title = daozai::tr!(
                    "选择此账号的 Codex 配置目录",
                    "Choose this account's Codex profile folder"
                );
                match pick_folder_for(title) {
                    Ok(Some(path)) => self.app.quota_set_source(path),
                    Err(_) => self.app.say(daozai::tr!(
                        "无法打开目录选择窗口",
                        "Could not open the folder picker"
                    )),
                    Ok(None) => {}
                }
            }
            _ => unreachable!(),
        }
    }

    #[cfg(windows)]
    pub(crate) fn toggle_autostart(&mut self, announce: bool) {
        let enabled = !self.autostart;
        if let Err(problem) = daozai::tray::set_autostart(enabled) {
            self.app.say(problem);
            return;
        }
        self.autostart = enabled;
        if announce {
            let text = if enabled {
                daozai::tr!("已设为开机启动", "Starts with Windows")
            } else {
                daozai::tr!("已取消开机启动", "Launch at startup disabled")
            };
            self.app.say(text);
        }
    }
    #[cfg(windows)]
    fn set_notification_access(&mut self, ctx: &egui::Context, command: Cmd) {
        let connect = !matches!(command, Cmd::DisconnectNotifications);
        let prefs = &mut self.app.settings;
        if connect {
            prefs.qq_only = matches!(command, Cmd::RequestQqNotifications);
        }
        prefs.read_notifications = connect;
        prefs.save();
        self.conversations.toasts.take();
        if !connect {
            self.conversations.filter = None;
            self.app.listener_status = daozai::tr!(
                "已断开，不再读取 Windows 通知",
                "Disconnected from Windows notifications"
            )
            .to_owned();
            return;
        }
        self.conversations.filter = daozai::messenger::NotificationFilter::active(prefs);
        self.app.listener_status = match daozai::system::connect_with_settings(ctx.clone(), prefs) {
            Ok(receiver) => {
                self.conversations.toasts = Some(receiver);
                daozai::tr!(
                    "正在请求 Windows 通知权限…",
                    "Requesting access to Windows notifications…"
                )
                .into()
            }
            Err(e) => {
                daozai::tr!("Windows 未允许读取通知：{}。需要相应的系统权限或应用身份。","Windows denied access to notifications: {}. Check permissions and app identity.";e.code())
            }
        };
    }
    #[cfg(windows)]
    fn open_conversation(&mut self, ctx: &egui::Context, unread: app::Unread) {
        use crate::OpenError;
        let existed = self.app.pending_messengers.contains(&unread);
        self.clear_exited_messengers(ctx);
        if !self.app.pending_messengers.contains(&unread) {
            if existed {
                self.app
                    .messenger_unavailable(OpenError::Exited.message(unread.source));
            }
            return;
        }
        let open = if self.conversations.request.is_some() {
            Err(OpenError::Busy)
        } else {
            self.conversations
                .windows
                .request(unread, &self.app.settings)
                .start(ctx.clone())
        };
        match open {
            Ok(listener) => self.conversations.request = Some((unread, listener)),
            Err(reason) => {
                if reason == OpenError::Unidentified {
                    self.app.reveal_messenger_notice(unread);
                }
                self.app
                    .messenger_unavailable(reason.message(unread.source));
                ctx.request_repaint();
            }
        }
    }
}
