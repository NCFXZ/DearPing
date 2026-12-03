use serde::Serialize;
use std::path::PathBuf;

/// Native window material that the OS draws behind the (transparent) popover webview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowBackdrop {
    /// No native material: the frontend draws its own opaque card, corners and shadow.
    #[default]
    None,
    /// Windows 10 1809+ / Windows 11 Acrylic (live blur of what is behind the window).
    Acrylic,
    /// macOS NSVisualEffectView vibrancy material.
    Vibrancy,
}

/// System look & feel exposed to the shared UI (accent colour, transparency, window material).
#[derive(Debug, Clone, Default, Serialize)]
pub struct SystemAppearance {
    /// System accent colour as `#RRGGBB`, if the OS exposes one.
    pub accent_color: Option<String>,
    /// Lighter accent shade intended for dark backgrounds (`#RRGGBB`).
    pub accent_color_light: Option<String>,
    /// Darker accent shade intended for light backgrounds (`#RRGGBB`).
    pub accent_color_dark: Option<String>,
    /// Material applied to the popover window by the platform shell.
    pub window_backdrop: WindowBackdrop,
    /// True when the OS draws the popover's corners, border and shadow (window = card size);
    /// the UI then fills the window edge-to-edge instead of drawing its own G3 card + shadow.
    pub native_window_frame: bool,
    /// True when the user asked the OS to reduce transparency (UI must use opaque surfaces).
    pub reduce_transparency: bool,
}

/// Platform-agnostic window coordinates (in physical or logical pixels, defined by adapter).
#[derive(Debug, Clone, Copy)]
pub struct WindowPosition {
    pub x: i32,
    pub y: i32,
}

/// Platform-agnostic anchor rectangle reported when the user interacts with tray / menu bar.
#[derive(Debug, Clone, Copy)]
pub struct TrayRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Platform-agnostic contract implemented separately in `windows/` and `macos/`.
/// `shared/` never invokes OS-specific APIs directly; it calls this trait instead.
pub trait PlatformAdapter: Send + Sync {
    /// Human-readable platform identifier ("windows" or "macos").
    fn platform_name(&self) -> &'static str;

    /// Directory where local persisted state (`state.json`) should be stored.
    fn app_data_dir(&self) -> PathBuf;

    /// Computes where the main popover panel should appear relative to the tray/menu bar icon.
    fn compute_popover_position(
        &self,
        tray_rect: Option<TrayRect>,
        monitor_width: u32,
        monitor_height: u32,
        scale_factor: f64,
        window_width: u32,
        window_height: u32,
    ) -> WindowPosition;

    /// Computes where the top dynamic notification card should appear (top-center / notch).
    fn compute_popup_position(
        &self,
        monitor_width: u32,
        scale_factor: f64,
        window_width: u32,
    ) -> WindowPosition;

    /// Applies OS-specific native window styling to the top popup (e.g., Win32 WS_EX_TOOLWINDOW |
    /// WS_EX_NOACTIVATE | WS_EX_TOPMOST on Windows, or NSPanel over full-screen spaces on macOS).
    fn configure_popup_window_raw(&self, raw_window_handle: usize);

    /// Applies OS-specific native styling to the tray/menu bar popover window.
    fn configure_popover_window_raw(&self, raw_window_handle: usize);

    /// Reads whether launch-at-login is currently enabled on this OS.
    fn is_autostart_enabled(&self) -> bool;

    /// Enables or disables launch-at-login for the current executable.
    fn set_autostart_enabled(&self, enabled: bool) -> Result<(), String>;

    /// Current system accent colour / transparency preference and the popover window material.
    /// Default: no native material and no accent (UI falls back to its built-in blue, opaque card).
    fn system_appearance(&self) -> SystemAppearance {
        SystemAppearance::default()
    }

    /// OS UI language tag for native menus when the user's language preference is automatic.
    fn system_locale(&self) -> Option<String> { None }

    /// Returns true when the system is likely presenting / sharing its screen
    /// (e.g. external display connected, presentation mode, or active remote screen share).
    fn is_screen_sharing_or_presenting(&self) -> bool {
        false
    }

    /// Excludes or includes the popup window from OS screen capture streams (e.g. Win32
    /// `WDA_EXCLUDEFROMCAPTURE` / macOS `NSWindowSharingNone`).
    fn set_popup_capture_excluded(&self, _raw_window_handle: usize, _excluded: bool) {}

    /// Launches or applies a downloaded update file (installer / executable / archive).
    /// Returns `Ok(true)` if the running app should exit so the update installer can replace it.
    fn install_update_file(&self, _file_path: &std::path::Path) -> Result<bool, String> {
        Err("Auto-install is not implemented on this platform yet".to_string())
    }

    /// Opens an external HTTP(S) URL in the default browser.
    fn open_external_url(&self, _url: &str) -> Result<(), String> {
        Err("Opening external URLs is not implemented on this platform yet".to_string())
    }
}
