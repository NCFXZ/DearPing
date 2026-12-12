use serde::{Deserialize, Serialize};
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

/// Tray artwork a host draws itself for the current state, as straight (not premultiplied)
/// RGBA rows of `width × height` pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayArtwork {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Independent display signals. A second desktop in extended mode has
/// neither signal unless a screen-sharing session is also active.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PopupPrivacyState {
    pub display_mirrored: bool,
    pub sharing_active: bool,
}

impl PopupPrivacyState {
    pub fn suppresses_popup(self, hide_when_sharing: bool) -> bool {
        self.display_mirrored || (hide_when_sharing && self.sharing_active)
    }
}

/// Only the notification shell changes with display geometry; content stays shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PopupShape {
    Plain,
    #[default]
    Notch,
    Capsule,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct PopupLayout {
    pub shape: PopupShape,
    /// Logical points reserved below a top-edge camera; the black shell still joins the edge.
    pub top_inset: f64,
    /// Physical-camera exclusion rectangle in logical points relative to the popup canvas.
    /// Zero width preserves the legacy compact pill on adapters without camera geometry.
    pub camera_width: f64,
    pub camera_height: f64,
    pub camera_top: f64,
}

impl PopupLayout {
    /// Mirrors the shared UI's reference-motion rule: plain screens and camera-aware layouts use
    /// the 1.1.0 notification interaction (native hover/click input, in-place queue handoff and
    /// UI-timed dismissal). Only the legacy camera-less notch default keeps the old spring path.
    pub fn uses_reference_motion(&self) -> bool {
        self.shape == PopupShape::Plain || self.camera_width > 0.0
    }
}

/// Visible popup geometry in the same logical top-left canvas as pointer events.
/// Transparent shadow/canvas margins are excluded from native input.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct PopupInputRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct PopupInputFrame {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub top_radius: f64,
    pub bottom_radius: f64,
    pub rounded: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PopupInputRegion {
    pub frame: Option<PopupInputFrame>,
    pub menu: Option<PopupInputRect>,
}

impl PopupInputRegion {
    /// Allow spring overshoot while rejecting non-finite or unbounded native paths.
    pub fn is_valid_for_canvas(&self, width: f64, height: f64) -> bool {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 { return false; }
        let rect_valid = |r: PopupInputRect| {
            [r.left, r.top, r.width, r.height].iter().all(|n| n.is_finite())
                && r.width >= 0.0 && r.height >= 0.0
                && r.left >= -width && r.top >= -height
                && r.left + r.width <= width * 2.0 && r.top + r.height <= height * 2.0
        };
        self.frame.as_ref().map_or(true, |f| {
            rect_valid(PopupInputRect { left: f.left, top: f.top, width: f.width, height: f.height })
                && [f.top_radius, f.bottom_radius].iter().all(|r| r.is_finite() && *r >= 0.0 && *r <= width.max(height))
        }) && self.menu.map_or(true, rect_valid)
    }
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

    /// Native adapters can own coordinate conversion and panel lifetime. Called on the UI
    /// thread; true means the adapter handled the action, false uses the Tauri fallback.
    fn position_popover_window_raw(&self, _raw: usize, _tray: Option<TrayRect>) -> bool { false }
    fn position_popup_window_raw(&self, _raw: usize) -> bool { false }
    fn show_popup_window_raw(&self, _raw: usize) -> bool { false }
    fn hide_popup_window_raw(&self, _raw: usize) -> bool { false }
    fn show_popover_window_raw(&self, _raw: usize) -> bool { false }
    fn hide_popover_window_raw(&self, _raw: usize) -> bool { false }
    fn is_popover_visible_raw(&self, _raw: usize) -> Option<bool> { None }
    fn set_popover_visibility_handler(&self, _handler: std::sync::Arc<dyn Fn(bool) + Send + Sync>) {}
    /// Match native input to the visible shell/menu, leaving other windows usable.
    fn set_popup_input_region(&self, _region: &PopupInputRegion) {}
    /// Temporarily allow the popup window to accept keyboard focus (e.g. inline reply input).
    fn set_popup_focusable(&self, _focusable: bool) {}
    /// System termination requests can bypass a runtime's programmatic exit event.
    /// Adapters intercept only their own application and request the shared quit flow.
    fn set_system_quit_handler(&self, _handler: std::sync::Arc<dyn Fn() + Send + Sync>) {}

    /// Finish a pending native termination request, if this is a system-initiated quit.
    fn complete_system_quit(&self) -> bool { false }

    /// Show a startup error when local data cannot be opened safely.
    fn report_startup_error(&self, _message: &str) {}

    /// Requests a visual collapse only. Adapters must not acknowledge or snooze a notification.
    fn set_popup_collapse_handler(&self, _handler: std::sync::Arc<dyn Fn() + Send + Sync>) {}
    /// Cursor position in the popup's logical, top-left canvas coordinates. Native
    /// adapters can supply this for nonactivating webviews without posting input.
    fn set_popup_pointer_handler(&self, _handler: std::sync::Arc<dyn Fn(f64, f64, bool) + Send + Sync>) {}

    /// Mouse-down coordinates, including input delivered to other native windows.
    fn set_popup_click_handler(&self, _handler: std::sync::Arc<dyn Fn(f64, f64, bool) + Send + Sync>) {}

    /// Notify the host when display geometry or mirroring changes. It will
    /// re-read privacy and geometry before positioning the notification.
    fn set_popup_display_change_handler(&self, _handler: std::sync::Arc<dyn Fn() + Send + Sync>) {}

    fn popup_layout(&self) -> PopupLayout { PopupLayout::default() }

    /// True while a primary mouse click on the native tray/menu-bar icon is in progress,
    /// so focus-loss blur does not hide the popover before the click toggles it closed.
    fn is_tray_click_active(&self) -> bool { false }

    /// Synchronizes whether the main popover is pinned open against outside clicks.
    fn set_popover_pinned_raw(&self, _pinned: bool) {}

    /// Alpha-only menu-bar artwork; other platforms retain the application icon.
    fn tray_icon_png(&self) -> Option<&'static [u8]> { None }
    /// Native tray/menu-bar anchor. Called on the UI thread while its handle is alive.
    fn configure_tray_icon_raw(&self, _raw: usize) {}

    /// Reflect the saved do-not-disturb preference in the native menu-bar artwork.
    fn set_tray_dnd(&self, _enabled: bool) {}

    /// Hosts that draw the tray icon per state return it here; it takes precedence over
    /// `tray_icon_png` and the application icon. Called on the UI thread.
    fn tray_artwork(&self, _dnd_enabled: bool) -> Option<TrayArtwork> { None }

    /// The host calls this when its tray artwork must be redrawn for a reason it observes
    /// itself, such as a taskbar theme change.
    fn set_tray_artwork_change_handler(&self, _handler: std::sync::Arc<dyn Fn() + Send + Sync>) {}

    /// Whether the shared updater can download and pass an asset to the native installer.
    fn supports_in_app_updates(&self) -> bool { true }

    /// Whether this release asset can be installed directly by the shared updater.
    fn can_install_update_asset(&self, _asset_name: &str) -> bool { self.supports_in_app_updates() }

    /// Starts a platform-managed updater on the UI thread. False selects the shared updater.
    /// The callback persists changes from its own UI and returns the saved preference.
    fn start_native_updater(
        &self,
        _auto_download: bool,
        _save_preference: std::sync::Arc<dyn Fn(bool) -> bool + Send + Sync>,
    ) -> bool { false }

    /// Opens the platform's update UI after a successful start.
    fn check_native_updates(&self) {}

    /// Applies a committed preference to the platform-managed updater on the UI thread.
    fn set_native_automatic_updates(&self, _enabled: bool) {}

    /// Receives the platform updater's progress. Set before `start_native_updater`.
    /// For `Found` and `ReadyToInstall`, false asks the updater to put the update
    /// away without showing it; true means the island now owns the answer.
    fn set_native_update_handler(&self, _handler: std::sync::Arc<dyn Fn(NativeUpdateEvent) -> bool + Send + Sync>) {}

    /// Answers the update the platform updater offers: true downloads or
    /// installs it, false puts it away until it is offered again. With no
    /// pending offer, true starts a user check that proceeds straight away.
    fn answer_native_update(&self, _accept: bool) {}

    /// Answers only the update and stage named by the island. Implementations
    /// run it on the UI thread, serialized with the updater's offer callbacks.
    fn answer_native_update_notice(&self, _accept: bool, _version: &str, _ready: bool) {}

    /// Requests another native offer or starts a background check. A true
    /// return only acknowledges the request, not a successful check or offer.
    fn remind_native_update(&self) -> bool { false }

    /// False means settings must show the capability limitation instead of a working switch.
    fn supports_popup_capture(&self) -> bool { true }

    /// Whether this host can detect active sharing to defer notifications.
    fn supports_screen_share_suppression(&self) -> bool { true }

    /// Bare development executables may lack the application identity required by the OS.
    fn supports_autostart(&self) -> bool { true }

    /// Whether this platform adapter registers a system-wide quick-send hotkey.
    fn supports_global_shortcut(&self) -> bool { false }

    /// Registers (or unregisters when `None`) the global quick-send shortcut.
    fn set_quick_send_shortcut(&self, _shortcut: Option<&crate::shortcut::ParsedShortcut>) -> Result<(), String> { Ok(()) }

    /// Temporarily releases the global hotkey so the shortcut recorder can receive it.
    fn suspend_quick_send_shortcut(&self) {}

    /// Installs the callback invoked when the global quick-send hotkey is pressed.
    fn set_quick_send_shortcut_handler(&self, _handler: std::sync::Arc<dyn Fn() + Send + Sync>) {}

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

    /// Legacy platform signal for active screen sharing or presentation mode.
    fn is_screen_sharing_or_presenting(&self) -> bool {
        false
    }

    /// Hosts with separate mirroring detection report it independently of the
    /// optional sharing preference. Older adapters retain their sharing policy.
    fn popup_privacy_state(&self) -> PopupPrivacyState {
        PopupPrivacyState {
            display_mirrored: false,
            sharing_active: self.supports_screen_share_suppression() && self.is_screen_sharing_or_presenting(),
        }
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

#[cfg(test)]
mod popup_input_tests {
    use super::*;

    fn expanded() -> PopupInputRegion {
        PopupInputRegion {
            frame: Some(PopupInputFrame { left: 61.0, top: 0.0, width: 398.0, height: 156.0,
                top_radius: 19.0, bottom_radius: 24.0, rounded: false }),
            menu: Some(PopupInputRect { left: 330.0, top: 40.0, width: 120.0, height: 150.0 }),
        }
    }

    #[test]
    fn visible_menu_and_spring_overshoot_fit_the_bounded_native_input_contract() {
        assert!(PopupInputRegion::default().is_valid_for_canvas(520.0, 224.0));
        let mut region = expanded();
        assert!(region.is_valid_for_canvas(520.0, 224.0));
        let frame = region.frame.as_mut().unwrap();
        frame.left -= 3.0; frame.top -= 0.5; frame.width += 6.0; frame.height += 4.0;
        assert!(region.is_valid_for_canvas(520.0, 224.0));
        let encoded = serde_json::to_string(&region).unwrap();
        let decoded: PopupInputRegion = serde_json::from_str(&encoded).unwrap();
        assert!(decoded.is_valid_for_canvas(520.0, 224.0));
        assert_eq!(decoded.menu.unwrap().width, 120.0);
    }

    #[test]
    fn only_plain_or_camera_layouts_use_the_reference_motion() {
        assert!(!PopupLayout::default().uses_reference_motion());
        assert!(PopupLayout { shape: PopupShape::Plain, ..Default::default() }.uses_reference_motion());
        assert!(PopupLayout { camera_width: 185.0, ..Default::default() }.uses_reference_motion());
        assert!(!PopupLayout { shape: PopupShape::Capsule, ..Default::default() }.uses_reference_motion());
    }

    #[test]
    fn invalid_native_geometry_never_reaches_a_path_builder() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0] {
            let mut region = expanded();
            region.frame.as_mut().unwrap().width = value;
            assert!(!region.is_valid_for_canvas(520.0, 224.0));
            let mut region = expanded();
            region.frame.as_mut().unwrap().bottom_radius = value;
            assert!(!region.is_valid_for_canvas(520.0, 224.0));
        }
        let mut region = expanded();
        region.menu.as_mut().unwrap().left = 10_000.0;
        assert!(!region.is_valid_for_canvas(520.0, 224.0));
        let mut region = expanded();
        region.frame.as_mut().unwrap().top = f64::NAN;
        assert!(!region.is_valid_for_canvas(520.0, 224.0));
        for (width, height) in [(0.0, 224.0), (520.0, f64::INFINITY), (f64::NAN, 224.0)] {
            assert!(!PopupInputRegion::default().is_valid_for_canvas(width, height));
        }
    }
}

/// Progress reported by a platform-managed updater.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeUpdateEvent {
    /// A check the user started is running.
    Checking,
    UpToDate,
    Failed(String),
    /// A newer version. `downloaded` is true when it only needs installing.
    Found { version: String, downloaded: bool, user_initiated: bool },
    Downloading { received: u64, expected: Option<u64> },
    Extracting,
    /// Downloading finished. `user_initiated` is false for automatic downloads.
    ReadyToInstall { version: String, user_initiated: bool },
    Installing,
    /// The updater closed its session; any unanswered offer is gone.
    Ended,
}
