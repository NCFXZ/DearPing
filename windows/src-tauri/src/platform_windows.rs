use crate::popup_native::{self, popup_input};
use dearping_core::platform::{
    PlatformAdapter, PopupInputRegion, PopupLayout, PopupPrivacyState, PopupShape, SystemAppearance,
    TrayArtwork, TrayRect, WindowBackdrop, WindowPosition,
};
use dearping_core::shortcut::ParsedShortcut;
use std::sync::{Arc, Mutex};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE, HWND, S_OK};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ,
};
use windows_sys::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUERY_USER_NOTIFICATION_STATE, QUNS_BUSY,
    QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, GetWindowDisplayAffinity, GetWindowLongPtrW, GetWindowPlacement, IsIconic,
    IsWindowVisible, MessageBoxW, SetWindowDisplayAffinity,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST, MB_ICONERROR, MB_OK,
    SM_REMOTESESSION, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SW_HIDE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR, WDA_NONE, WINDOWPLACEMENT,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MINIMIZE,
};

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const APP_VALUE_NAME: &str = "DearPing";
const ACCENT_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent";
const DWM_SUBKEY: &str = "Software\\Microsoft\\Windows\\DWM";
const PERSONALIZE_SUBKEY: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const NT_VERSION_SUBKEY: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
/// Windows 10 1809 — first build where Acrylic blur-behind is available.
const ACRYLIC_MIN_BUILD: u32 = 17763;
/// Windows 10 2004 added window exclusion (older builds can blank the captured window).
const CAPTURE_EXCLUSION_MIN_BUILD: u32 = 19041;

pub struct WindowsPlatformAdapter {
    quick_send_hotkey: crate::quick_send_hotkey::QuickSendHotkey,
    build_number: u32,
    capture_result: Mutex<Option<CaptureAffinity>>,
}

#[derive(PartialEq, Eq)]
struct CaptureAffinity {
    requested: u32,
    result: Result<(), String>,
}

/// Keep the named handle alive until the UI event loop exits. Separate test/data profiles
/// can run independently; the same profile is exclusive across Windows login sessions.
pub struct ProfileInstance(HANDLE);

impl Drop for ProfileInstance {
    fn drop(&mut self) { unsafe { CloseHandle(self.0); } }
}

fn profile_mutex_name(profile_dir: &Path) -> String {
    // Stable FNV-1a, rather than DefaultHasher whose algorithm is not a cross-version contract.
    let path = profile_dir.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let hash = path.bytes().fold(0xcbf29ce484222325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3));
    format!("Global\\DearPing-Profile-{hash:016x}")
}

pub fn acquire_profile_instance(profile_dir: &Path) -> Option<ProfileInstance> {
    let name = to_wide_null(&profile_mutex_name(profile_dir));
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if handle.is_null() { return None; }
        if GetLastError() == ERROR_ALREADY_EXISTS { CloseHandle(handle); return None; }
        Some(ProfileInstance(handle))
    }
}

impl WindowsPlatformAdapter {
    pub fn new() -> Self {
        Self {
            quick_send_hotkey: crate::quick_send_hotkey::QuickSendHotkey::default(),
            build_number: windows_build_number(),
            capture_result: Mutex::new(None),
        }
    }

}

impl PlatformAdapter for WindowsPlatformAdapter {
    fn platform_name(&self) -> &'static str {
        "windows"
    }

    fn app_data_dir(&self) -> PathBuf {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("DearPing");
        }
        std::env::temp_dir().join("DearPing")
    }

    fn system_locale(&self) -> Option<String> {
        let mut buffer = [0u16; 85];
        let length = unsafe {
            LCIDToLocaleName(GetUserDefaultUILanguage() as u32, buffer.as_mut_ptr(), buffer.len() as i32, 0)
        };
        (length > 1).then(|| String::from_utf16_lossy(&buffer[..length as usize - 1]))
    }

    fn compute_popover_position(
        &self,
        tray_rect: Option<TrayRect>,
        monitor_width: u32,
        monitor_height: u32,
        scale_factor: f64,
        window_width: u32,
        window_height: u32,
    ) -> WindowPosition {
        // The popover window is exactly the card size: corners, border and shadow are drawn by DWM
        // (no transparent shadow margins any more), so the window edge is the visible edge.
        let shadow_pad = 0;
        let edge_gap = (12.0 * scale_factor).round() as i32;
        let taskbar_height = (48.0 * scale_factor).round() as i32;
        let mon_w = monitor_width as i32;
        let mon_h = monitor_height as i32;
        let win_w = window_width as i32;
        let win_h = window_height as i32;

        if let Some(rect) = tray_rect {
            let center_x = (rect.x + rect.width / 2.0).round() as i32;
            let raw_x = center_x - win_w / 2;
            let min_x = edge_gap - shadow_pad;
            let max_x = mon_w - win_w + shadow_pad - edge_gap;
            let x = raw_x.clamp(min_x, max_x.max(min_x));

            // If tray icon is in the lower half of the screen (standard Windows taskbar), open cleanly above it.
            let y = if rect.y as i32 > mon_h / 2 {
                (rect.y.round() as i32 - win_h + shadow_pad - edge_gap).max(0)
            } else {
                ((rect.y + rect.height).round() as i32 - shadow_pad + edge_gap)
                    .min((mon_h - win_h).max(0))
            };
            return WindowPosition { x, y };
        }

        WindowPosition {
            x: (mon_w - win_w + shadow_pad - edge_gap).max(0),
            y: (mon_h - win_h - taskbar_height + shadow_pad - edge_gap).max(0),
        }
    }

    fn compute_popup_position(
        &self,
        monitor_width: u32,
        _scale_factor: f64,
        window_width: u32,
    ) -> WindowPosition {
        let x = ((monitor_width as i32) - (window_width as i32)) / 2;
        WindowPosition { x: x.max(0), y: 0 }
    }

    fn position_popup_window_raw(&self, raw: usize) -> bool {
        raw != 0 && popup_native::position_on_primary_work_area(raw as HWND)
    }

    fn configure_popup_window_raw(&self, raw_window_handle: usize) {
        if raw_window_handle == 0 {
            return;
        }
        let hwnd = raw_window_handle as HWND;
        let can_route_input = popup_native::configure_input_routing(hwnd);
        // Keep the current routing of an already-layered surface; a new one starts click-through
        // until the sampler sees the cursor over the visible shell.
        let click_through = can_route_input && (if unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32
            & windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_LAYERED != 0
        {
            popup_native::is_click_through(hwnd)
        } else {
            popup_input().default_click_through()
        });
        unsafe {
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next_style = (ex_style & !((WS_EX_APPWINDOW | WS_EX_NOACTIVATE) as isize))
                | (WS_EX_TOOLWINDOW as isize)
                | (if popup_input().is_focusable(hwnd) { 0 } else { WS_EX_NOACTIVATE as isize })
                | (WS_EX_TOPMOST as isize);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_style);
            popup_native::set_click_through(hwnd, click_through);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    /// The notification uses the shared plain-screen shell on every Windows display: no notch or
    /// capsule geometry, and no camera cutout to wrap.
    fn popup_layout(&self) -> PopupLayout {
        PopupLayout { shape: PopupShape::Plain, ..PopupLayout::default() }
    }

    /// Shown without activation and without tao's style reset, which would drop the layered,
    /// tool-window and no-activate bits that keep the surface out of focus and click-through.
    fn show_popup_window_raw(&self, raw: usize) -> bool {
        if raw == 0 { return false; }
        let hwnd = raw as HWND;
        unsafe {
            if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 { ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        popup_input().shown(hwnd);
        true
    }

    fn hide_popup_window_raw(&self, raw: usize) -> bool {
        if raw == 0 { return false; }
        popup_input().set_focusable(false);
        popup_input().hidden();
        unsafe { ShowWindow(raw as HWND, SW_HIDE); }
        true
    }

    fn set_popup_focusable(&self, focusable: bool) {
        popup_input().set_focusable(focusable);
    }

    fn report_startup_error(&self, message: &str) {
        let title = to_wide_null(APP_VALUE_NAME);
        let message = to_wide_null(message);
        unsafe { MessageBoxW(std::ptr::null_mut(), message.as_ptr(), title.as_ptr(), MB_ICONERROR | MB_OK); }
    }

    fn set_popup_input_region(&self, region: &PopupInputRegion) {
        popup_input().set_region(region);
    }

    fn set_popup_pointer_handler(&self, handler: Arc<dyn Fn(f64, f64, bool) + Send + Sync>) {
        popup_input().set_pointer_handler(handler);
    }

    fn set_popup_click_handler(&self, handler: Arc<dyn Fn(f64, f64, bool) + Send + Sync>) {
        popup_input().set_click_handler(handler);
    }

    fn set_popup_display_change_handler(&self, handler: Arc<dyn Fn() + Send + Sync>) {
        popup_input().set_display_handler(handler);
    }

    /// The macOS menu-bar double heart in the taskbar's ink color; the front heart turns the
    /// do-not-disturb color while it is on.
    fn tray_artwork(&self, dnd_enabled: bool) -> Option<TrayArtwork> {
        crate::tray_artwork::artwork(dnd_enabled, crate::tray_artwork::taskbar_is_light())
    }

    fn set_tray_artwork_change_handler(&self, handler: Arc<dyn Fn() + Send + Sync>) {
        crate::tray_artwork::watch_taskbar_theme(handler);
    }

    fn configure_popover_window_raw(&self, raw_window_handle: usize) {
        if raw_window_handle == 0 {
            return;
        }
        let hwnd = raw_window_handle as HWND;
        unsafe {
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next_style = (ex_style & !(WS_EX_APPWINDOW as isize)) | (WS_EX_TOOLWINDOW as isize);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_style);

            // Windows 11: system rounded corners for the undecorated popover (no-op on Windows 10).
            let corner = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &corner as *const _ as *const core::ffi::c_void,
                std::mem::size_of_val(&corner) as u32,
            );
        }
    }

    /// Placement stays with the shared host (returns false); this only takes a hidden popover out
    /// of a system minimize first, so every opening is the same plain show.
    fn position_popover_window_raw(&self, raw: usize, _tray: Option<TrayRect>) -> bool {
        if raw != 0 {
            leave_system_minimize(raw as HWND);
        }
        false
    }

    fn supports_global_shortcut(&self) -> bool {
        self.quick_send_hotkey.supports()
    }

    fn set_quick_send_shortcut_handler(&self, handler: Arc<dyn Fn() + Send + Sync>) {
        self.quick_send_hotkey.set_handler(handler);
    }

    fn set_quick_send_shortcut(&self, shortcut: Option<&ParsedShortcut>) -> Result<(), String> {
        self.quick_send_hotkey.set(shortcut)
    }

    fn suspend_quick_send_shortcut(&self) {
        self.quick_send_hotkey.suspend();
    }

    fn is_autostart_enabled(&self) -> bool {
        let subkey = to_wide_null(RUN_SUBKEY);
        let value_name = to_wide_null(APP_VALUE_NAME);
        let mut hkey: HKEY = std::ptr::null_mut();
        unsafe {
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_READ,
                &mut hkey,
            ) != ERROR_SUCCESS
            {
                return false;
            }
            let mut data_type: u32 = 0;
            let mut data_len: u32 = 0;
            let status = RegQueryValueExW(
                hkey,
                value_name.as_ptr(),
                std::ptr::null_mut(),
                &mut data_type,
                std::ptr::null_mut(),
                &mut data_len,
            );
            RegCloseKey(hkey);
            status == ERROR_SUCCESS && data_len > 0
        }
    }

    fn set_autostart_enabled(&self, enabled: bool) -> Result<(), String> {
        // Resolve all fallible process metadata before opening a registry handle.
        let enabled_value = if enabled {
            let exe_path = std::env::current_exe().map_err(|e| e.to_string())?;
            Some(to_wide_null(&format!("\"{}\"", exe_path.to_string_lossy())))
        } else { None };
        let subkey = to_wide_null(RUN_SUBKEY);
        let value_name = to_wide_null(APP_VALUE_NAME);
        let mut hkey: HKEY = std::ptr::null_mut();

        unsafe {
            let open_status = RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut hkey);
            if open_status != ERROR_SUCCESS {
                return Err(format!("无法打开 Windows 自启注册表项 (code {open_status})"));
            }

            let res = if let Some(wide) = enabled_value {
                let byte_len = (wide.len() * std::mem::size_of::<u16>()) as u32;
                let st = RegSetValueExW(
                    hkey,
                    value_name.as_ptr(),
                    0,
                    REG_SZ,
                    wide.as_ptr() as *const u8,
                    byte_len,
                );
                if st == ERROR_SUCCESS {
                    Ok(())
                } else {
                    Err(format!("写入开机自启失败 (code {st})"))
                }
            } else {
                let st = RegDeleteValueW(hkey, value_name.as_ptr());
                if st == ERROR_SUCCESS || st == 2 {
                    Ok(())
                } else {
                    Err(format!("取消开机自启失败 (code {st})"))
                }
            };

            RegCloseKey(hkey);
            res
        }
    }

    fn system_appearance(&self) -> SystemAppearance {
        let (accent_color, accent_color_light, accent_color_dark) = self.read_accent();
        let reduce_transparency =
            read_reg_dword(HKEY_CURRENT_USER, PERSONALIZE_SUBKEY, "EnableTransparency") == Some(0);
        let window_backdrop = if self.build_number >= ACRYLIC_MIN_BUILD {
            WindowBackdrop::Acrylic
        } else {
            WindowBackdrop::None
        };
        SystemAppearance {
            accent_color,
            accent_color_light,
            accent_color_dark,
            window_backdrop,
            reduce_transparency,
            native_window_frame: true,
        }
    }

    fn is_screen_sharing_or_presenting(&self) -> bool {
        unsafe {
            // Extra monitors alone do not mean screen sharing. Capture exclusion is
            // handled separately with WDA_EXCLUDEFROMCAPTURE; respect explicit RDP/presentation states.
            let mut state: QUERY_USER_NOTIFICATION_STATE = 0;
            let notification_state = (SHQueryUserNotificationState(&mut state) == S_OK).then_some(state);
            // "Busy" is also reported for invisible always-on-top overlays (e.g. GPU overlays) that
            // fill a monitor without being the app the user is looking at; require a real one.
            let foreground_full_screen = matches!(notification_state, Some(QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN))
                && foreground_fills_its_monitor();
            notification_suppressed(GetSystemMetrics(SM_REMOTESESSION) != 0, notification_state, foreground_full_screen)
        }
    }

    /// Duplicated displays always defer the notification (keeping it unread); RDP, presentation
    /// and full-screen states follow the user's hide-while-sharing preference.
    fn popup_privacy_state(&self) -> PopupPrivacyState {
        PopupPrivacyState {
            display_mirrored: popup_native::displays_mirrored(),
            sharing_active: self.is_screen_sharing_or_presenting(),
        }
    }

    fn supports_popup_capture(&self) -> bool {
        self.build_number >= CAPTURE_EXCLUSION_MIN_BUILD && self.capture_result.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref().is_none_or(|attempt| attempt.result.is_ok())
    }

    fn set_popup_capture_excluded(&self, raw_window_handle: usize, excluded: bool) {
        if raw_window_handle == 0 {
            return;
        }
        let hwnd = raw_window_handle as HWND;
        let requested = if excluded {
            if self.build_number >= CAPTURE_EXCLUSION_MIN_BUILD { WDA_EXCLUDEFROMCAPTURE } else { WDA_MONITOR }
        } else {
            WDA_NONE
        };
        let attempt = CaptureAffinity { requested, result: set_capture_affinity(hwnd, requested) };
        let mut status = self.capture_result.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if status.as_ref() != Some(&attempt) {
            if let Err(error) = &attempt.result {
                eprintln!("DearPing could not set popup capture affinity to {requested:#x}: {error}");
            }
            *status = Some(attempt);
        }
    }

    fn can_install_update_asset(&self, asset_name: &str) -> bool {
        dearping_core::updater::is_windows_setup_asset(asset_name)
    }

    fn install_update_file(&self, file_path: &Path) -> Result<bool, String> {
        let can_install = file_path
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| self.can_install_update_asset(name));
        if !can_install {
            return Err("Only the Windows setup installer can be launched in app".to_string());
        }

        Command::new(file_path)
            .arg("/UPDATE")
            .spawn()
            .map_err(|e| format!("Failed to launch update installer: {e}"))?;
        Ok(true)
    }

    fn open_external_url(&self, url: &str) -> Result<(), String> {
        if !dearping_core::updater::is_trusted_release_page(url) {
            return Err("Only this application's HTTPS release page is permitted".to_string());
        }
        Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
        Ok(())
    }
}

fn set_capture_affinity(hwnd: HWND, requested: u32) -> Result<(), String> {
    unsafe {
        if SetWindowDisplayAffinity(hwnd, requested) == 0 {
            return Err(format!("SetWindowDisplayAffinity failed (Win32 {})", GetLastError()));
        }
        let mut actual = WDA_NONE;
        if GetWindowDisplayAffinity(hwnd, &mut actual) == 0 {
            return Err(format!("GetWindowDisplayAffinity failed (Win32 {})", GetLastError()));
        }
        if actual != requested {
            return Err(format!("Windows reported affinity {actual:#x}"));
        }
    }
    Ok(())
}

fn notification_suppressed(remote_session: bool, state: Option<QUERY_USER_NOTIFICATION_STATE>, foreground_full_screen: bool) -> bool {
    remote_session || matches!(state, Some(QUNS_PRESENTATION_MODE))
        || (foreground_full_screen && matches!(state, Some(QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN)))
}

/// True when the active application (not the desktop shell) covers its whole monitor, as a
/// slideshow, video or game does.
fn foreground_fills_its_monitor() -> bool {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONULL};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowRect};
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() { return false; }
        let mut class = [0u16; 32];
        let length = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        if matches!(String::from_utf16_lossy(&class[..length]).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
            return false;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let mut rect = std::mem::zeroed();
        if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 || GetWindowRect(hwnd, &mut rect) == 0 {
            return false;
        }
        covers(rect, info.rcMonitor)
    }
}

fn covers(window: windows_sys::Win32::Foundation::RECT, monitor: windows_sys::Win32::Foundation::RECT) -> bool {
    window.left <= monitor.left && window.top <= monitor.top && window.right >= monitor.right && window.bottom >= monitor.bottom
}

/// "Show desktop" and "minimize all" also minimize the popover, which the shared host then hides.
/// Restoring that iconic window while the notification-area overflow flyout is handling the tray
/// click hands focus straight back to the flyout, so the popover closes again on that blur.
/// Leaving the minimized state while still hidden, at the normal frame, turns the next opening
/// into the same plain show as any other.
fn leave_system_minimize(hwnd: HWND) {
    unsafe {
        // A visible window is left to the shared host, which hides it through the runtime first.
        if IsIconic(hwnd) == 0 || IsWindowVisible(hwnd) != 0 {
            return;
        }
        let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
        placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(hwnd, &mut placement) == 0 {
            return;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_MINIMIZE as isize));
        let frame = placement.rcNormalPosition;
        SetWindowPos(hwnd, std::ptr::null_mut(), frame.left, frame.top, frame.right - frame.left,
            frame.bottom - frame.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// Reads a raw registry value (any type) into a byte buffer.
fn read_reg_bytes(root: HKEY, subkey: &str, value: &str) -> Option<Vec<u8>> {
    let subkey_w = to_wide_null(subkey);
    let value_w = to_wide_null(value);
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        if RegOpenKeyExW(root, subkey_w.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return None;
        }
        let mut data_type: u32 = 0;
        let mut data_len: u32 = 0;
        let mut ok = RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            std::ptr::null_mut(),
            &mut data_type,
            std::ptr::null_mut(),
            &mut data_len,
        ) == ERROR_SUCCESS;
        let mut buf = vec![0u8; data_len as usize];
        if ok && data_len > 0 {
            ok = RegQueryValueExW(
                hkey,
                value_w.as_ptr(),
                std::ptr::null_mut(),
                &mut data_type,
                buf.as_mut_ptr(),
                &mut data_len,
            ) == ERROR_SUCCESS;
            buf.truncate(data_len as usize);
        }
        RegCloseKey(hkey);
        (ok && !buf.is_empty()).then_some(buf)
    }
}

fn read_reg_dword(root: HKEY, subkey: &str, value: &str) -> Option<u32> {
    let bytes = read_reg_bytes(root, subkey, value)?;
    (bytes.len() >= 4).then(|| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read_reg_string(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    let bytes = read_reg_bytes(root, subkey, value)?;
    let wide: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&c| c != 0)
        .collect();
    Some(String::from_utf16_lossy(&wide))
}

fn rgb_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Windows build number used for Acrylic and capture exclusion capability.
fn windows_build_number() -> u32 {
    read_reg_string(HKEY_LOCAL_MACHINE, NT_VERSION_SUBKEY, "CurrentBuildNumber")
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

impl WindowsPlatformAdapter {
    /// System accent colour from Settings › Personalisation › Colours.
    /// `AccentPalette` holds 8 RGBA swatches: Light3, Light2, Light1, Accent, Dark1, Dark2, Dark3, —.
    fn read_accent(&self) -> (Option<String>, Option<String>, Option<String>) {
        let palette = read_reg_bytes(HKEY_CURRENT_USER, ACCENT_SUBKEY, "AccentPalette")
            .filter(|p| p.len() >= 32);
        let swatch = |i: usize| {
            palette
                .as_ref()
                .map(|p| rgb_hex(p[i * 4], p[i * 4 + 1], p[i * 4 + 2]))
        };
        // Palette base swatch = SystemAccentColor. DWM AccentColor (0xAABBGGRR) is only a fallback:
        // it is the title-bar colour and can differ from the accent (e.g. wallpaper-derived).
        let base = swatch(3).or_else(|| {
            read_reg_dword(HKEY_CURRENT_USER, DWM_SUBKEY, "AccentColor").map(|v| {
                rgb_hex((v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, ((v >> 16) & 0xFF) as u8)
            })
        });
        (base, swatch(1), swatch(4))
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_installs_only_setup_executables_in_app() {
        let adapter = WindowsPlatformAdapter::new();
        assert!(adapter.can_install_update_asset("DearPing_1.2.1_x64-setup.exe"));
        for name in ["DearPing.msi", "DearPing.zip", "DearPing.exe"] {
            assert!(!adapter.can_install_update_asset(name));
            assert_eq!(
                adapter.install_update_file(Path::new(name)).unwrap_err(),
                "Only the Windows setup installer can be launched in app"
            );
        }
    }

    #[test]
    fn global_profile_lock_blocks_duplicates_but_allows_isolated_profiles() {
        let path = std::env::temp_dir().join(format!("dearping-profile-mutex-{}", std::process::id()));
        assert!(profile_mutex_name(&path).starts_with("Global\\DearPing-Profile-"));
        let first = acquire_profile_instance(&path).expect("first profile instance");
        assert!(acquire_profile_instance(&path).is_none());
        let other = acquire_profile_instance(&path.join("other")).expect("independent profile");
        drop(first);
        assert!(acquire_profile_instance(&path).is_some());
        drop(other);
        assert_eq!(profile_mutex_name(Path::new("C:\\Users\\Test\\DearPing")), profile_mutex_name(Path::new("c:/users/test/dearping/")));
    }

    #[test]
    fn ordinary_desktop_is_not_suppressed_but_explicit_privacy_and_focus_states_are() {
        assert!(!notification_suppressed(false, None, false));
        assert!(!notification_suppressed(false, Some(windows_sys::Win32::UI::Shell::QUNS_ACCEPTS_NOTIFICATIONS), true));
        assert!(notification_suppressed(true, None, false));
        assert!(notification_suppressed(false, Some(QUNS_PRESENTATION_MODE), false));
        for state in [QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN] {
            assert!(notification_suppressed(false, Some(state), true), "a real full-screen app");
            assert!(!notification_suppressed(false, Some(state), false), "an overlay reporting busy over a normal desktop");
        }
    }

    #[test]
    fn full_screen_means_the_window_covers_its_monitor() {
        use windows_sys::Win32::Foundation::RECT;
        let monitor = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
        assert!(covers(monitor, monitor));
        assert!(covers(RECT { left: -1928, top: -8, right: 8, bottom: 1088 }, monitor), "maximized-style overhang");
        assert!(!covers(RECT { left: -1920, top: 0, right: 0, bottom: 1032 }, monitor), "work area above the taskbar");
    }

    #[test]
    fn popover_stays_inside_small_and_scaled_monitor_bounds() {
        let adapter = WindowsPlatformAdapter::new();
        for (width, height, scale) in [(1920, 1080, 1.0), (2560, 1440, 1.5), (320, 240, 2.0)] {
            for (x, y) in [(0.0, 0.0), (width as f64 - 24.0, height as f64 - 24.0)] {
                let p = adapter.compute_popover_position(Some(TrayRect {x, y, width:24.0, height:24.0}), width, height, scale, 366, 482);
                assert!(p.x >= 0 && p.y >= 0);
                if width >= 366 { assert!(p.x + 366 <= width as i32); }
                if height >= 482 { assert!(p.y + 482 <= height as i32); }
            }
        }
    }
}
