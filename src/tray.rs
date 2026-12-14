//! Explorer notification area, instance activation, and the user's startup preference.
mod icon;
mod menu;
mod startup;
mod window;
use std::{
    cell::Cell,
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    time::Duration,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::Threading::ExitProcess,
    UI::WindowsAndMessaging::{PostMessageW, WM_APP, WM_CLOSE},
};
pub use {
    icon::play_health_sound,
    startup::{autostart_enabled, set_autostart, single_instance},
    window::activate_existing,
};
const PRODUCT: &str = "Jino的小岛";
pub const WM_TRAY: u32 = WM_APP + 9;
pub const WM_TRAY_DUMP: u32 = WM_APP + 2;
pub const WM_TRAY_MENU: u32 = WM_APP + 3;
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub autostart: bool,
    pub pet: bool,
    pub minimal: bool,
    pub active_only: bool,
}
impl State {
    fn bits(self) -> u8 {
        u8::from(self.autostart) | u8::from(self.pet) << 1 | u8::from(self.minimal) << 2 | u8::from(self.active_only) << 3
    }
    fn decode(flags: u8) -> Self {
        Self {
            autostart: flags & 1 != 0,
            pet: flags & 2 != 0,
            minimal: flags & 4 != 0,
            active_only: flags & 8 != 0,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    TogglePet,
    OpenSettings,
    OpenAbout,
    OpenAppearance,
    OpenCalendar,
    ToggleMinimal,
    ToggleActiveOnly,
    ToggleAutostart,
}
struct Context {
    flags: Arc<AtomicU8>,
    events: Sender<Event>,
    before_exit: Box<dyn Fn() + Send>,
    icon: icon::Image,
    added: Cell<bool>,
    generation: Cell<u32>,
    explorer: u32,
}
impl Context {
    fn state(&self) -> State {
        State::decode(self.flags.load(Ordering::Relaxed))
    }
    fn publish(&self, h: HWND) {
        self.added.set(icon::publish(h, self.icon.0));
        self.generation.set(self.generation.get().saturating_add(1));
    }
}
pub struct Tray {
    hwnd: HWND,
    events: Receiver<Event>,
    shared: Arc<AtomicU8>,
}
impl Tray {
    pub fn start(state: State) -> Option<Self> {
        Self::start_with_exit(state, || {})
    }
    pub(crate) fn start_with_exit(
        state: State,
        on_quit: impl Fn() + Send + 'static,
    ) -> Option<Self> {
        let shared = Arc::new(AtomicU8::new(state.bits()));
        let flags = shared.clone();
        let (tx, events) = mpsc::channel();
        let (ready, port) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("island-notification-area".into())
            .spawn(move || window::serve(flags, tx, Box::new(on_quit), ready))
            .ok()?;
        let address = port.recv_timeout(Duration::from_secs(3)).ok()?;
        Some(Self {
            hwnd: HWND(address as *mut _),
            events,
            shared,
        })
    }
    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }
    pub fn sync(&self, state: State) {
        self.shared.store(state.bits(), Ordering::Relaxed);
    }
    pub fn notify(&self, title: &str, message: &str, sound: bool) {
        icon::balloon(self.hwnd, title, message, sound);
    }
    pub fn poll(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
    pub fn exit_process(&self) -> ! {
        icon::remove(self.hwnd);
        unsafe { ExitProcess(0) }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}
#[cfg(test)]
mod contracts;
#[cfg(test)]
mod tests;
#[cfg(test)]
use {
    icon::{load_embedded_icon, load_resource_icon},
    menu::{
        labels, menu_items, popup_menu, CMD_ABOUT, CMD_EXIT, CMD_MASCOT, CMD_MINIMAL, CMD_START,
    },
    window::request_existing_window,
    windows::Win32::UI::WindowsAndMessaging::DestroyMenu,
};
