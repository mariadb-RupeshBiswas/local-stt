//! Where the user is typing, so the pill shows on that screen.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

/// The app that owns the focused window ("Safari", "code"), if known; for Insights and the terminal checks, never logged.
pub fn app_name() -> Option<String> {
    #[cfg(target_os = "macos")]
    return macos::app_name();
    #[cfg(windows)]
    return crate::notes::callnames::foreground_exe();
    #[cfg(not(any(target_os = "macos", windows)))]
    return None;
}

/// The frontmost app's bundle id on macOS, which no translation changes.
#[cfg(target_os = "macos")]
pub fn bundle_id() -> Option<String> {
    macos::bundle_id()
}

/// Centre of the focused window in desktop units (points on macOS, pixels on Windows), if known.
pub fn window_centre() -> Option<(f64, f64)> {
    #[cfg(target_os = "macos")]
    return macos::window_centre();
    #[cfg(windows)]
    return windows::window_centre();
    #[cfg(not(any(target_os = "macos", windows)))]
    return None;
}
