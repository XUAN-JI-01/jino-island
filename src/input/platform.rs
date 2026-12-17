use super::{Context, State, Stroke, SwitchKeys, INTENT_LIFETIME};
use std::{
    cell::{Cell, RefCell},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Instant,
};
use windows::Win32::{
    Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
    System::{Com::*, LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount64},
    UI::{
        Input::{Ime::ImmGetDefaultIMEWnd, KeyboardAndMouse::GetKeyboardLayout},
        TextServices::*,
        WindowsAndMessaging::*,
    },
};

thread_local! {
    // Only the enabled Dock slots participate, on the UI thread that installed
    // the existing input-language listener. No keystroke history is retained.
    static SLOTS:Cell<usize>=const{Cell::new(0)};
    static DOCK_REQUEST:Cell<Option<usize>>=const{Cell::new(None)};
    static PRESSED:Cell<u16>=const{Cell::new(0)};
}
pub(crate) fn dock_count(n:usize){
    SLOTS.set(n.min(9));
    if n==0 {PRESSED.set(0);DOCK_REQUEST.set(None);}
}
pub(crate) fn dock_key()->Option<usize>{DOCK_REQUEST.take()}
fn dock_combination(vk:u32,held:u16,down:bool)->bool{
    if !(0x31..=0x39).contains(&vk){return false;}
    let slot=(vk-0x31) as usize;
    let mask=1u16<<slot;
    let old=PRESSED.get();
    if !down {PRESSED.set(old&!mask);return old&mask!=0;}
    if held&super::WIN==0 || held&!super::WIN!=0 || slot>=SLOTS.get(){return false;}
    if old&mask==0 {DOCK_REQUEST.set(Some(slot));}
    PRESSED.set(old|mask);
    true
}
#[test]
fn only_claim_bound_dock_numbers(){
    dock_count(2);
    assert!(!dock_combination(0x31,0,true));
    assert!(!dock_combination(0x32,super::WIN|super::SHIFT,true));
    assert!(!dock_combination(0x33,super::WIN,true));
    assert!(dock_combination(0x32,super::WIN,true));
    assert_eq!(dock_key(),Some(1));
    assert!(dock_combination(0x32,super::WIN,true));
    assert_eq!(dock_key(),None);
    assert!(dock_combination(0x32,0,false));
    dock_count(0);
    assert!(!dock_combination(0x31,super::WIN,true));
}
static ACTIVE: AtomicBool = AtomicBool::new(false);
static LAST_GESTURE: AtomicU64 = AtomicU64::new(0);
pub(crate) fn monitoring() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}
pub(crate) fn switch_recent() -> bool {
    let seen = LAST_GESTURE.load(Ordering::Relaxed);
    seen != 0
        && unsafe { GetTickCount64() }.saturating_sub(seen) <= INTENT_LIFETIME.as_millis() as u64
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Focus {
    window: HWND,
    control: HWND,
}
impl Focus {
    fn query() -> Option<Self> {
        unsafe {
            let window = GetForegroundWindow();
            if window.0.is_null() {
                return None;
            }
            let owner = GetWindowThreadProcessId(window, None);
            if owner == 0 {
                return None;
            }
            let mut info = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as _,
                ..Default::default()
            };
            let control = match GetGUIThreadInfo(owner, &mut info) {
                Ok(()) if !info.hwndFocus.0.is_null() => info.hwndFocus,
                _ => window,
            };
            Some(Self { window, control })
        }
    }
    fn context(self) -> Context {
        (self.window.0 as usize, self.control.0 as usize)
    }
}
fn ime_mode(window: HWND) -> Option<bool> {
    let ime = unsafe { ImmGetDefaultIMEWnd(window) };
    if ime.0.is_null() {
        return None;
    }
    let query = |index| unsafe {
        let mut value = 0;
        let result = SendMessageTimeoutW(
            ime,
            WM_IME_CONTROL,
            WPARAM(index),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            30,
            Some(&mut value),
        );
        (result.0 != 0).then_some(value)
    };
    match query(5)? {
        0 => Some(false),
        _ => query(1).map(|mode| mode & 1 != 0),
    }
}
struct Profiles {
    manager: Option<ITfInputProcessorProfileMgr>,
    initialized: bool,
}
impl Profiles {
    fn new() -> Self {
        unsafe {
            let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            Self {
                manager: CoCreateInstance(
                    &CLSID_TF_InputProcessorProfiles,
                    None,
                    CLSCTX_INPROC_SERVER,
                )
                .ok(),
                initialized,
            }
        }
    }
    fn selected(&self) -> Option<(u128, u128)> {
        unsafe {
            let mut entry = TF_INPUTPROCESSORPROFILE::default();
            self.manager
                .as_ref()?
                .GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut entry)
                .ok()?;
            if entry.dwProfileType != TF_PROFILETYPE_INPUTPROCESSOR {
                return None;
            }
            Some((entry.clsid.to_u128(), entry.guidProfile.to_u128()))
        }
    }
}
impl Drop for Profiles {
    fn drop(&mut self) {
        drop(self.manager.take());
        if self.initialized {
            unsafe {
                CoUninitialize();
            }
        }
    }
}
thread_local! {
    static PROFILES:Profiles=Profiles::new();
    static INTENT:RefCell<SwitchKeys>=RefCell::new(Default::default());
    static RETRY:Cell<Option<Instant>>=const{Cell::new(None)};
}

pub(super) fn snapshot(detail: bool) -> Option<State> {
    let focus = Focus::query()?;
    let owner = unsafe { GetWindowThreadProcessId(focus.control, None) };
    if owner == 0 {
        return None;
    }
    let layout = unsafe { GetKeyboardLayout(owner) }.0 as usize;
    if layout == 0 {
        return None;
    }
    let native = if detail && matches!(layout & 1023, 4 | 17 | 18) {
        ime_mode(focus.control)
    } else {
        None
    };
    let profile = if detail {
        PROFILES.with(Profiles::selected)
    } else {
        None
    };
    (Focus::query() == Some(focus)).then(|| State {
        context: focus.context(),
        layout,
        profile,
        native,
    })
}

pub struct Shortcuts(HHOOK);
impl Shortcuts {
    /// Called on the GUI thread. A disabled setting or a locked session releases the native hook.
    pub fn sync(slot: &mut Option<Self>, enabled: bool) {
        if !enabled {
            *slot = None;
            return;
        }
        if slot.is_some() {
            return;
        }
        RETRY.with(|last| {
            let now = Instant::now();
            if last
                .get()
                .is_some_and(|at| now.saturating_duration_since(at).as_secs() < 3)
            {
                return;
            }
            last.set(Some(now));
            *slot = Self::start();
        })
    }
    pub fn sync_feedback(slot: &mut Option<Self>, language: bool, actions: bool) {
        super::actions::enable(actions);
        Self::sync(slot, language || actions || SLOTS.get()>0);
        ACTIVE.store(language && slot.is_some(), Ordering::Relaxed);
    }
    pub fn start() -> Option<Self> {
        if crate::system::screen_locked() {
            return None;
        }
        let module = unsafe { GetModuleHandleW(None) }.ok()?;
        let hook =
            unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(filter), HINSTANCE(module.0), 0) }
                .ok()?;
        INTENT.with(|intent| *intent.borrow_mut() = SwitchKeys::default());
        ACTIVE.store(true, Ordering::Relaxed);
        Some(Self(hook))
    }
    pub fn allows(&self, id: Context) -> bool {
        INTENT.with(|i| i.borrow_mut().allows(id, Instant::now()))
    }
    pub fn clear(&self) {
        INTENT.with(|i| i.borrow_mut().clear());
        LAST_GESTURE.store(0, Ordering::Relaxed);
    }
}
impl Drop for Shortcuts {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Relaxed);
        unsafe {
            let _ = UnhookWindowsHookEx(self.0);
        }
        self.clear();
    }
}
unsafe extern "system" fn filter(code: i32, message: WPARAM, param: LPARAM) -> LRESULT {
    if code == 0 && param.0 != 0 {
        let keyboard = unsafe { &*(param.0 as *const KBDLLHOOKSTRUCT) };
        let down = matches!(message.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        if !keyboard.flags.contains(LLKHF_INJECTED) {
            let held=INTENT.with_borrow(|intent|intent.held);
            if dock_combination(keyboard.vkCode,held,down){return LRESULT(1);}
            if down {
                super::actions::shortcut(keyboard.vkCode, held);
            }
            let stroke = Stroke::classify(keyboard.vkCode);
            INTENT.with(|cell| {
                let mut intent = cell.borrow_mut();
                let context = if !monitoring() { None } else { match stroke {
                    Stroke::Modifier(_) => Focus::query().map(Focus::context),
                    Stroke::Space if down && intent.held & super::WIN != 0 => {
                        Focus::query().map(Focus::context)
                    }
                    _ => None,
                }};
                intent.event(stroke, down, context, Instant::now());
                if intent.armed.is_none() {
                    LAST_GESTURE.store(0, Ordering::Relaxed);
                } else if context.is_some() {
                    LAST_GESTURE.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
                }
            });
        }
    }
    unsafe { CallNextHookEx(None, code, message, param) }
}
