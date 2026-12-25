//! Platform integration: credentials, screen capture, hotkeys, shell links, environment info.

pub mod external;
pub mod hotkey;
pub mod info;
pub mod screen;
pub mod secrets;

#[cfg(target_os = "windows")]
mod region;

#[cfg(target_os = "windows")]
mod win32;

pub use external::{open_external_url, validate_external_url};
pub use hotkey::{
    parse_hotkey, GlobalHotkeys, HotkeyAction, HotkeySpec, DEFAULT_QUICK_CAPTURE_HOTKEY,
};
pub use info::{detect_platform_info, PlatformInfo};
pub use screen::{
    capture_fullscreen_png, capture_region_png, screen_capture_info, RegionCaptureOutcome,
    ScreenCaptureInfo,
};
pub use secrets::{resolve_startup_api_key, KeyringSecretStore, MemorySecretStore};

/// Call once at process startup before creating any window.
///
/// On Windows this opts the process into Per-Monitor V2 DPI awareness so the
/// frozen virtual desktop, the region-selection overlay and the main window all
/// share physical-pixel coordinates. It is a no-op elsewhere and is safe to call
/// when the windowing backend already configured DPI awareness.
pub fn init_desktop_process() {
    #[cfg(target_os = "windows")]
    {
        win32::enable_per_monitor_dpi_awareness();
    }
}

/// Hide L.A.R.P.Y.'s own visible top-level windows before a fresh capture.
/// Returns true when at least one window was hidden.
pub fn hide_own_windows() -> bool {
    #[cfg(target_os = "windows")]
    {
        win32::hide_own_windows()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Restore L.A.R.P.Y.'s own main window after a capture completes or is cancelled.
pub fn restore_own_windows() -> bool {
    #[cfg(target_os = "windows")]
    {
        win32::restore_own_windows()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Toggle the main window visibility for the global show/hide hotkey.
/// Returns true when a window was found and toggled.
pub fn toggle_own_window_visibility() -> bool {
    #[cfg(target_os = "windows")]
    {
        win32::toggle_own_window_visibility()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Keep a remembered window position usable after monitor layout changes.
pub fn ensure_window_on_screen(x: i32, y: i32, width: u32, height: u32) -> (i32, i32) {
    #[cfg(target_os = "windows")]
    {
        win32::ensure_window_on_screen(x, y, width, height)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (width, height);
        (x, y)
    }
}
