use std::collections::{HashMap, HashSet};

use crate::models::{MessengerId, RawNotificationEvent};

#[cfg(target_os = "windows")]
mod windows;

#[cfg(not(target_os = "windows"))]
mod other;

#[derive(Debug, Default)]
pub struct OsScanOutput {
    pub toast_events: Vec<RawNotificationEvent>,
    pub badge_events: Vec<RawNotificationEvent>,
    pub window_events: Vec<RawNotificationEvent>,
    pub running_apps: HashSet<MessengerId>,
    pub detected_channels: HashSet<MessengerId>,
    pub phonelink_channels: HashSet<MessengerId>,
    pub phonelink_running: bool,
    pub notes: HashMap<MessengerId, String>,
    pub wpn_available: bool,
}

pub fn scan_os_sources(enabled_auto_messengers: &HashSet<MessengerId>, lang: crate::models::Language) -> OsScanOutput {
    #[cfg(target_os = "windows")]
    {
        windows::scan_windows(enabled_auto_messengers, lang)
    }

    #[cfg(not(target_os = "windows"))]
    {
        other::scan_other(enabled_auto_messengers, lang)
    }
}

pub fn cleanup_os_temp() {
    #[cfg(target_os = "windows")]
    {
        windows::cleanup_windows_temp();
    }
}

pub fn open_messenger_window(messenger: MessengerId) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        windows::open_messenger_windows(messenger)
    }

    #[cfg(not(target_os = "windows"))]
    {
        other::open_messenger_other(messenger)
    }
}

#[cfg(target_os = "windows")]
pub fn set_hwnd_bounds(
    hwnd: *mut core::ffi::c_void,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    show: bool,
    activate: bool,
) {
    windows::set_hwnd_bounds(hwnd, x, y, w, h, show, activate);
}

#[cfg(target_os = "windows")]
pub fn hide_hwnd(hwnd: *mut core::ffi::c_void) {
    windows::hide_hwnd(hwnd);
}

#[cfg(target_os = "windows")]
pub fn is_hwnd_visible(hwnd: *mut core::ffi::c_void) -> bool {
    windows::is_hwnd_visible(hwnd)
}
