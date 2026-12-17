//! Windows status, the active desktop, user-selected files and approved notifications.
mod avoid;
mod devices;
mod files;
#[path = "notification_wake.rs"]
pub(crate) mod notification_wake;
mod toast_history;
mod toast_signals;
mod toasts;
#[path = "system/windows.rs"]
mod window_state;
pub(crate) mod task_windows;
pub(crate) use avoid::{avoidance_executable, avoidance_windows, is_browser_process};
pub(crate) use window_state::{active_executable,foreground_app_identity, visible_desktop_window};
pub use {
    avoid::browser_at_top,
    devices::{
        idle_seconds, observe, screen_locked, set_volume, toggle_mute, NetworkKind, Observation,
        Snapshot,
    },
    files::{drag_file, pick_files, pick_files_for, pick_folder_for},
    toasts::{connect, connect_with_settings, Incoming, Notifications},
    window_state::fullscreen,
};
#[cfg(test)]
mod avoidance_tests;
#[cfg(test)]
mod fullscreen_follow_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
use {
    avoid::{
        avoidance_candidates, avoidance_for_window, avoidance_matches, avoidance_window_handles,
        browser_overlaps_island, window_covers_side,
    },
    files::file_data_object,
    notification_wake::NotificationEvent,
    std::{
        collections::HashMap,
        sync::{mpsc, Arc},
        time::{Duration, Instant},
    },
    toast_history::{NotificationBaseline, ToastVersion},
    toast_signals::{
        wait_for_notification_refresh, NOTIFICATION_ACCOUNT_SAMPLE, NOTIFICATION_MIN_GAP,
        NOTIFICATION_POLL_FALLBACK,
    },
    toasts::sender_identity,
    window_state::{covering_monitor, keeps_fullscreen, process_image_path, Foreground},
    windows::Win32::{
        Foundation::{HWND, RECT},
        System::Threading::GetCurrentProcessId,
        UI::WindowsAndMessaging::*,
    },
};
