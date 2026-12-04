use dearping_core::platform::{
    NativeUpdateEvent, PlatformAdapter, PopupInputRegion, PopupLayout, PopupPrivacyState, PopupShape, SystemAppearance, TrayRect, WindowBackdrop,
    WindowPosition,
};
use std::ffi::{c_char, c_int, CStr, CString};
use std::fs::{File, OpenOptions};
use std::fmt;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};

type PopupCollapseHandler = Arc<dyn Fn() + Send + Sync>;
static POPUP_COLLAPSE_HANDLER: OnceLock<Mutex<Option<PopupCollapseHandler>>> = OnceLock::new();
static POPUP_DISPLAY_CHANGE_HANDLER: OnceLock<Mutex<Option<PopupCollapseHandler>>> = OnceLock::new();
type PopupPointerHandler = Arc<dyn Fn(f64, f64, bool) + Send + Sync>;
static POPUP_POINTER_HANDLER: OnceLock<Mutex<Option<PopupPointerHandler>>> = OnceLock::new();
type PopupClickHandler = Arc<dyn Fn(f64, f64, bool) + Send + Sync>;
static POPUP_CLICK_HANDLER: OnceLock<Mutex<Option<PopupClickHandler>>> = OnceLock::new();
type SystemQuitHandler = Arc<dyn Fn() + Send + Sync>;
static SYSTEM_QUIT_HANDLER: OnceLock<Mutex<Option<SystemQuitHandler>>> = OnceLock::new();
type PopoverVisibilityHandler = Arc<dyn Fn(bool) + Send + Sync>;
static POPOVER_VISIBILITY_HANDLER: OnceLock<Mutex<Option<PopoverVisibilityHandler>>> = OnceLock::new();
type QuickSendShortcutHandler = Arc<dyn Fn() + Send + Sync>;
static QUICK_SEND_SHORTCUT_HANDLER: OnceLock<Mutex<Option<QuickSendShortcutHandler>>> = OnceLock::new();
type AutomaticUpdatePreferenceSaver = Arc<dyn Fn(bool) -> bool + Send + Sync>;
static AUTOMATIC_UPDATE_PREFERENCE_SAVER: OnceLock<Mutex<Option<AutomaticUpdatePreferenceSaver>>> = OnceLock::new();

type NativeUpdateHandler = Arc<dyn Fn(NativeUpdateEvent) -> bool + Send + Sync>;
static NATIVE_UPDATE_HANDLER: OnceLock<Mutex<Option<NativeUpdateHandler>>> = OnceLock::new();

/// Event numbers and flags match `updater.m`.
fn native_update_event(kind: c_int, text: String, flags: c_int, received: u64, expected: u64) -> Option<NativeUpdateEvent> {
    let downloaded = flags & 1 != 0;
    let user_initiated = flags & 2 != 0;
    Some(match kind {
        0 => NativeUpdateEvent::Checking,
        1 => NativeUpdateEvent::UpToDate,
        2 => NativeUpdateEvent::Failed(text),
        3 => NativeUpdateEvent::Found { version: text, downloaded, user_initiated },
        4 => NativeUpdateEvent::Downloading { received, expected: (expected > 0).then_some(expected) },
        5 => NativeUpdateEvent::Extracting,
        6 => NativeUpdateEvent::ReadyToInstall { version: text, user_initiated },
        7 => NativeUpdateEvent::Installing,
        8 => NativeUpdateEvent::Ended,
        _ => return None,
    })
}

extern "C" fn report_native_update(kind: c_int, text: *const c_char, flags: c_int, received: u64, expected: u64) -> c_int {
    let text = if text.is_null() { String::new() } else { unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned() };
    let Some(event) = native_update_event(kind, text, flags, received, expected) else { return 1; };
    let handler = NATIVE_UPDATE_HANDLER.get()
        .and_then(|slot| slot.lock().ok().and_then(|handler| handler.clone()));
    // Without a host handler the offer stays with Sparkle rather than vanishing.
    c_int::from(handler.is_none_or(|handler| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handler(event))).unwrap_or(true)
    }))
}

extern "C" fn save_automatic_update_preference(enabled: c_int) -> c_int {
    let save = AUTOMATIC_UPDATE_PREFERENCE_SAVER.get()
        .and_then(|slot| slot.lock().ok().and_then(|saver| saver.clone()));
    c_int::from(save.is_some_and(|save| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| save(enabled != 0)))
            .unwrap_or(false)
    }))
}

extern "C" fn system_quit_callback() {
    let callback = SYSTEM_QUIT_HANDLER.get()
        .and_then(|slot| slot.lock().ok().and_then(|handler| handler.clone()));
    if let Some(callback) = callback {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback())).is_err() {
            eprintln!("DearPing system quit callback panicked");
        }
    }
}

extern "C" fn popup_collapse_callback() {
    let callback = POPUP_COLLAPSE_HANDLER.get()
        .and_then(|slot| slot.lock().ok().and_then(|handler| handler.clone()));
    // Release the slot lock before invoking Tauri so a callback can register or
    // emit another event without deadlocking. Never unwind across Objective-C.
    if let Some(callback) = callback {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback())).is_err() {
            eprintln!("DearPing popup collapse callback panicked");
        }
    }
}

extern "C" fn popup_display_change_callback() {
    let callback = POPUP_DISPLAY_CHANGE_HANDLER.get()
        .and_then(|slot| slot.lock().ok().and_then(|handler| handler.clone()));
    if let Some(callback) = callback {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback())).is_err() {
            eprintln!("DearPing display change callback panicked");
        }
    }
}

extern "C" fn popup_pointer_callback(x: f64, y: f64, inside_window: i32) {
    let callback = POPUP_POINTER_HANDLER.get()
        .and_then(|slot| slot.lock().ok().and_then(|handler| handler.clone()));
    if let Some(callback) = callback {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(x, y, inside_window != 0))).is_err() {
            eprintln!("DearPing popup pointer callback panicked");
        }
    }
}

extern "C" fn popup_click_callback(x: f64, y: f64, inside_window: i32) {
    let callback = POPUP_CLICK_HANDLER.get()
        .and_then(|slot| slot.lock().ok().and_then(|handler| handler.clone()));
    if let Some(callback) = callback {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(x, y, inside_window != 0))).is_err() {
            eprintln!("DearPing popup click callback panicked");
        }
    }
}

extern "C" fn popover_visibility_callback(visible: c_int) {
    let callback = POPOVER_VISIBILITY_HANDLER.get()
        .and_then(|slot| slot.lock().ok().and_then(|handler| handler.clone()));
    if let Some(callback) = callback {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(visible != 0))).is_err() {
            eprintln!("DearPing popover visibility callback panicked");
        }
    }
}

extern "C" fn quick_send_shortcut_callback() {
    let callback = QUICK_SEND_SHORTCUT_HANDLER.get()
        .and_then(|slot| slot.lock().ok().and_then(|handler| handler.clone()));
    if let Some(callback) = callback {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback())).is_err() {
            eprintln!("DearPing quick send shortcut callback panicked");
        }
    }
}

#[repr(C)]
struct NativeAppearance {
    red: f64,
    green: f64,
    blue: f64,
    reduce_transparency: i32,
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct NativeCameraGeometry {
    width: f64,
    height: f64,
    top: f64,
}

#[repr(C)]
#[derive(Default)]
struct NativePopupDisplayGeometry {
    shape: i32,
    inset: f64,
    camera: NativeCameraGeometry,
}

// Keep the native front-heart color in sync with the existing DND design token.
const UI_STYLES: &str = include_str!("../../../shared/ui/src/styles.css");
const fn css_find(bytes: &[u8], from: usize, needle: &[u8]) -> usize {
    let mut i = from;
    while i + needle.len() <= bytes.len() {
        let mut j = 0;
        while j < needle.len() && bytes[i + j] == needle[j] { j += 1; }
        if j == needle.len() { return i; }
        i += 1;
    }
    panic!("Missing native menu DND design token");
}
const fn css_value_start(css: &str, scope: &[u8], token: &[u8]) -> usize {
    let bytes = css.as_bytes();
    let start = css_find(bytes, 0, scope) + scope.len();
    let end = css_find(bytes, start, b"}");
    let mut value = css_find(bytes, start, token) + token.len();
    assert!(value < end, "Native menu DND token is outside its CSS scope");
    while value < end && (bytes[value] == b' ' || bytes[value] == b'\n') { value += 1; }
    value
}
const fn css_rgb(css: &str, scope: &[u8], token: &[u8]) -> u32 {
    let bytes = css.as_bytes();
    let start = css_value_start(css, scope, token);
    assert!(bytes[start] == b'#', "Native DND color must be a hex design token");
    let mut value = 0;
    let mut i = 1;
    while i <= 6 {
        let digit = bytes[start + i];
        let nibble = match digit {
            b'0'..=b'9' => digit - b'0', b'a'..=b'f' => digit - b'a' + 10,
            b'A'..=b'F' => digit - b'A' + 10, _ => panic!("Invalid native DND color token"),
        };
        value = value * 16 + nibble as u32;
        i += 1;
    }
    assert!(bytes[start + 7] == b';', "Native DND color must have six hex digits");
    value
}
const DND_LIGHT_RGB: u32 = css_rgb(UI_STYLES, b":root {", b"--dnd:");
const DND_DARK_RGB: u32 = css_rgb(UI_STYLES, b":root[data-theme=\"dark\"] {", b"--dnd:");

extern "C" {
    fn dp_set_system_quit_callback(callback: Option<extern "C" fn()>);
    fn dp_complete_system_quit() -> c_int;
    fn dp_start_native_updater(
        auto_download: c_int,
        save_preference: extern "C" fn(c_int) -> c_int,
        report_update: extern "C" fn(c_int, *const c_char, c_int, u64, u64) -> c_int,
    ) -> c_int;
    fn dp_check_native_updates();
    fn dp_set_native_automatic_updates(enabled: c_int);
    fn dp_answer_native_update(accept: c_int);
    fn dp_answer_native_update_notice(accept: c_int, version: *const c_char, ready: c_int);
    fn dp_remind_native_update() -> c_int;
    fn dp_report_startup_error(message: *const c_char);
    fn dp_set_popup_input_region(frame: *const f64, frame_count: usize, menu: *const f64, menu_count: usize);
    fn dp_set_popup_focusable(focusable: i32);
    fn dp_configure_popup(raw: usize) -> i32;
    fn dp_position_popup(raw: usize, requested_shape: i32) -> i32;
    fn dp_show_popup(raw: usize) -> i32;
    fn dp_hide_popup(raw: usize) -> i32;
    fn dp_popup_display_geometry(out: *mut NativePopupDisplayGeometry);
    fn dp_record_popup_layout(shape: i32, inset: f64);
    fn dp_set_popup_collapse_callback(callback: Option<extern "C" fn()>);
    fn dp_set_popup_pointer_callback(callback: Option<extern "C" fn(f64, f64, i32)>);
    fn dp_set_popup_click_callback(callback: Option<extern "C" fn(f64, f64, i32)>);
    fn dp_configure_popover(raw: usize) -> i32;
    fn dp_show_popover(raw: usize) -> c_int;
    fn dp_hide_popover(raw: usize) -> c_int;
    fn dp_is_popover_visible(raw: usize) -> c_int;
    fn dp_set_popover_visibility_callback(callback: Option<extern "C" fn(c_int)>);
    fn dp_set_popover_pinned(pinned: c_int);
    fn dp_configure_tray_icon(raw: usize);
    fn dp_set_tray_dnd(enabled: i32);
    fn dp_is_tray_click_active() -> i32;
    fn dp_set_dnd_heart_images(back: *const u8, back_length: usize, front: *const u8, front_length: usize, light_rgb: u32, dark_rgb: u32);
    fn dp_popup_privacy_state() -> i32;
    fn dp_set_hide_during_remote(enabled: i32);
    fn dp_set_popup_display_change_callback(callback: Option<extern "C" fn()>);
    fn dp_position_popover(raw: usize) -> i32;
    fn dp_system_appearance(out: *mut NativeAppearance);
    fn dp_system_locale(out: *mut c_char, capacity: usize);
    fn dp_application_support(out: *mut c_char, capacity: usize);
    fn dp_autostart_enabled() -> i32;
    fn dp_autostart_supported() -> i32;
    fn dp_set_autostart(enabled: i32, error_out: *mut c_char, capacity: usize) -> i32;
    fn dp_set_quick_send_shortcut_callback(callback: Option<extern "C" fn()>);
    fn dp_set_quick_send_shortcut(enabled: i32, mod_bits: u32, key_name: *const c_char) -> i32;
    fn dp_suspend_quick_send_shortcut();
}

pub struct MacosPlatformAdapter {
    data_dir: PathBuf,
    // Service Management is keyed to the app bundle, independent of its profile.
    allows_system_autostart: bool,
    shape_override: Option<PopupShape>,
    test_camera: Option<NativeCameraGeometry>,
}

impl MacosPlatformAdapter {
    pub fn new() -> Self {
        let (data_dir, allows_system_autostart) = if let Some(path) = std::env::var_os("DEARPING_DATA_DIR") {
            let path = PathBuf::from(path);
            assert!(path.is_absolute(), "DEARPING_DATA_DIR must be an absolute path; refusing to use real user data as a fallback");
            let is_default = same_profile_path(&path, &default_app_data_dir());
            (path, is_default)
        } else {
            (default_app_data_dir(), true)
        };
        let shape_override = display_shape_override(std::env::var("DEARPING_DISPLAY_SHAPE").ok().as_deref());
        let fixture_value = match std::env::var("DEARPING_TEST_CAMERA") {
            Ok(value) => Some(value),
            Err(std::env::VarError::NotPresent) => None,
            Err(std::env::VarError::NotUnicode(_)) => panic!("Invalid DEARPING_TEST_CAMERA: width,height,top must be UTF-8 text"),
        };
        #[cfg(debug_assertions)]
        let isolated_profile = !allows_system_autostart;
        #[cfg(not(debug_assertions))]
        let isolated_profile = false;
        let test_camera = resolve_test_camera(
            fixture_value.as_deref(), cfg!(debug_assertions), isolated_profile, shape_override,
        ).unwrap_or_else(|error| panic!("{error}"));
        Self {
            data_dir,
            allows_system_autostart,
            shape_override,
            test_camera,
        }
    }

    #[cfg(debug_assertions)]
    pub fn uses_default_profile(&self) -> bool {
        same_profile_path(&self.data_dir, &default_app_data_dir())
    }
}

fn detected_popup_shape(native_code: i32) -> PopupShape {
    match native_code {
        1 => PopupShape::Notch,
        2 => PopupShape::Capsule,
        _ => PopupShape::Plain,
    }
}

fn resolve_popup_layout(
    env_override: Option<PopupShape>,
    detected: PopupShape,
    safe_inset: f64,
    hardware_camera: NativeCameraGeometry,
    test_camera: Option<NativeCameraGeometry>,
) -> PopupLayout {
    let shape = env_override.unwrap_or(detected);
    let camera_shell = matches!(shape, PopupShape::Notch | PopupShape::Capsule);
    let mut top_inset = if camera_shell {
        // Explicit env overrides simulate a 32pt camera band on ordinary displays.
        // Automatic detection never invents a hardware cutout.
        if env_override.is_some() && safe_inset == 0.0 { 32.0 } else { safe_inset }
    } else { 0.0 };
    let mut camera = if camera_shell { hardware_camera } else { NativeCameraGeometry::default() };
    if camera_shell && env_override.is_some() && (camera.width <= 0.0 || camera.height <= 0.0) {
        camera = NativeCameraGeometry { width: 185.0, height: 32.0, top: 0.0 };
        top_inset = top_inset.max(32.0);
    }
    if let Some(simulated) = test_camera {
        camera = simulated;
        top_inset = top_inset.max(camera.top + camera.height);
    }
    PopupLayout {
        shape, top_inset,
        camera_width: camera.width,
        camera_height: camera.height,
        camera_top: camera.top,
    }
}

fn default_app_data_dir() -> PathBuf {
    let mut buffer = [0 as c_char; 4096];
    unsafe { dp_application_support(buffer.as_mut_ptr(), buffer.len()) };
    let path = native_string(&buffer);
    // AppKit resolves the user's home independently of cwd and HOME overrides.
    assert!(!path.is_empty(), "macOS Application Support is unavailable");
    PathBuf::from(path)
}

fn same_profile_path(left: &Path, right: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    if let (Ok(left), Ok(right)) = (left.metadata(), right.metadata()) {
        return (left.dev(), left.ino()) == (right.dev(), right.ino());
    }
    // A first-run profile may not exist yet. Resolve each existing ancestor
    // before appending the missing components, including paths through symlinks.
    let resolve = |path: &Path| {
        let mut result = PathBuf::new();
        for component in path.components() {
            if component == std::path::Component::ParentDir {
                result.pop();
            } else {
                result.push(component);
                if let Ok(existing) = result.canonicalize() { result = existing; }
            }
        }
        result
    };
    resolve(left) == resolve(right)
}

fn display_shape_override(value: Option<&str>) -> Option<PopupShape> {
    match value {
        Some("plain") => Some(PopupShape::Plain),
        Some("notch") => Some(PopupShape::Notch),
        Some("capsule") => Some(PopupShape::Capsule),
        _ => None,
    }
}

fn resolve_test_camera(
    value: Option<&str>, debug_build: bool, isolated_profile: bool, shape: Option<PopupShape>,
) -> Result<Option<NativeCameraGeometry>, String> {
    let Some(value) = value else { return Ok(None); };
    if !debug_build || !isolated_profile || !matches!(shape, Some(PopupShape::Notch | PopupShape::Capsule)) {
        return Err("DEARPING_TEST_CAMERA requires a debug build, an explicit absolute DEARPING_DATA_DIR, and DEARPING_DISPLAY_SHAPE=notch or capsule; refusing simulated geometry for a normal profile or automatic display detection".into());
    }
    let invalid = || "Invalid DEARPING_TEST_CAMERA: expected width,height,top with finite values, 0 < width <= 520, height >= 1, top >= 0, and top + height <= 48".to_string();
    let values: Vec<f64> = value.split(',').map(|part| part.trim().parse::<f64>())
        .collect::<Result<_, _>>().map_err(|_| invalid())?;
    if values.len() != 3 || values.iter().any(|value| !value.is_finite()) {
        return Err(invalid());
    }
    let (width, height, top) = (values[0], values[1], values[2]);
    if width <= 0.0 || width > 520.0 || height < 1.0 || top < 0.0 || top + height > 48.0 {
        return Err(invalid());
    }
    Ok(Some(NativeCameraGeometry { width, height, top }))
}

/// The advisory lock stays open for the whole process. Never delete the lock
/// file on exit: unlinking a live lock lets another process lock a new inode.
pub struct ProfileInstance(File);

#[derive(Debug)]
pub enum ProfileLockError {
    AlreadyRunning,
    Io { operation: &'static str, source: io::Error },
}

impl fmt::Display for ProfileLockError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyRunning => formatter.write_str("DearPing profile is already in use"),
            Self::Io { operation, source } => write!(formatter, "{operation}: {source}"),
        }
    }
}

impl Drop for ProfileInstance {
    fn drop(&mut self) {
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN); }
    }
}

pub fn acquire_profile_instance(profile_dir: &Path) -> Result<ProfileInstance, ProfileLockError> {
    let io_error = |operation, source| ProfileLockError::Io { operation, source };
    std::fs::create_dir_all(profile_dir).map_err(|e| io_error("Create profile directory", e))?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(profile_dir.join(".instance.lock"))
        .map_err(|e| io_error("Open profile lock", e))?;
    if !file.metadata().map_err(|e| io_error("Inspect profile lock", e))?.is_file() {
        return Err(io_error("Open profile lock", io::Error::new(io::ErrorKind::InvalidData, "Lock must be a regular file")));
    }
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let error = io::Error::last_os_error();
        return Err(if error.kind() == io::ErrorKind::WouldBlock { ProfileLockError::AlreadyRunning }
            else { io_error("Acquire profile lock", error) });
    }
    Ok(ProfileInstance(file))
}

fn native_string(buffer: &[c_char]) -> String {
    // All bridge string functions always terminate their destination buffer.
    unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_string_lossy().into_owned()
}

impl PlatformAdapter for MacosPlatformAdapter {
    fn platform_name(&self) -> &'static str { "macos" }
    fn app_data_dir(&self) -> PathBuf { self.data_dir.clone() }
    fn report_startup_error(&self, message: &str) {
        if let Ok(message) = CString::new(message) {
            unsafe { dp_report_startup_error(message.as_ptr()) };
        }
    }

    fn compute_popover_position(
        &self, tray: Option<TrayRect>, width: u32, height: u32,
        scale: f64, window_width: u32, window_height: u32,
    ) -> WindowPosition {
        // Fallback only. The native hook uses NSScreen.visibleFrame in AppKit
        // points; shared monitor dimensions here are physical pixels.
        let gap = (8.0 * scale).round() as i32;
        let x = tray.map(|r| (r.x + r.width / 2.0).round() as i32 - window_width as i32 / 2)
            .unwrap_or(width as i32 - window_width as i32 - gap);
        let y = tray.map(|r| (r.y + r.height).round() as i32 + gap).unwrap_or(gap);
        WindowPosition {
            x: x.clamp(0, width.saturating_sub(window_width) as i32),
            y: y.clamp(0, height.saturating_sub(window_height) as i32),
        }
    }

    fn compute_popup_position(&self, width: u32, _scale: f64, window_width: u32) -> WindowPosition {
        WindowPosition { x: width.saturating_sub(window_width) as i32 / 2, y: 0 }
    }

    fn configure_popup_window_raw(&self, raw: usize) { unsafe { dp_configure_popup(raw); } }
    fn configure_popover_window_raw(&self, raw: usize) { unsafe { dp_configure_popover(raw); } }
    fn configure_tray_icon_raw(&self, raw: usize) {
        let back = include_bytes!("../icons/menu-back-template.png");
        let front = include_bytes!("../icons/menu-front-template.png");
        unsafe {
            dp_set_dnd_heart_images(back.as_ptr(), back.len(), front.as_ptr(), front.len(), DND_LIGHT_RGB, DND_DARK_RGB);
            dp_configure_tray_icon(raw);
        }
    }
    fn set_tray_dnd(&self, enabled: bool) { unsafe { dp_set_tray_dnd(i32::from(enabled)); } }
    fn set_popup_input_region(&self, region: &PopupInputRegion) {
        let frame=region.frame.as_ref().map(|f| [f.left,f.top,f.width,f.height,f.top_radius,f.bottom_radius,if f.rounded {1.0}else{0.0}]);
        let menu=region.menu.as_ref().map(|r| [r.left,r.top,r.width,r.height]);
        unsafe { dp_set_popup_input_region(frame.as_ref().map_or(std::ptr::null(),|v|v.as_ptr()),frame.as_ref().map_or(0,|v|v.len()),
            menu.as_ref().map_or(std::ptr::null(),|v|v.as_ptr()),menu.as_ref().map_or(0,|v|v.len())); }
    }
    fn set_popup_focusable(&self, focusable: bool) {
        unsafe { dp_set_popup_focusable(i32::from(focusable)); }
    }
    fn set_system_quit_handler(&self, handler: Arc<dyn Fn() + Send + Sync>) {
        let slot = SYSTEM_QUIT_HANDLER.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(handler);
        unsafe { dp_set_system_quit_callback(Some(system_quit_callback)) };
    }
    fn complete_system_quit(&self) -> bool { unsafe { dp_complete_system_quit() != 0 } }
    fn set_popup_display_change_handler(&self, handler: Arc<dyn Fn() + Send + Sync>) {
        let slot = POPUP_DISPLAY_CHANGE_HANDLER.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(handler);
        unsafe { dp_set_popup_display_change_callback(Some(popup_display_change_callback)) };
    }
    fn set_popup_collapse_handler(&self, handler: Arc<dyn Fn() + Send + Sync>) {
        let slot = POPUP_COLLAPSE_HANDLER.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(handler);
        unsafe { dp_set_popup_collapse_callback(Some(popup_collapse_callback)) };
    }
    fn set_popup_pointer_handler(&self, handler: Arc<dyn Fn(f64, f64, bool) + Send + Sync>) {
        let slot = POPUP_POINTER_HANDLER.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(handler);
        unsafe { dp_set_popup_pointer_callback(Some(popup_pointer_callback)) };
    }
    fn set_popup_click_handler(&self, handler: Arc<dyn Fn(f64, f64, bool) + Send + Sync>) {
        let slot = POPUP_CLICK_HANDLER.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(handler);
        unsafe { dp_set_popup_click_callback(Some(popup_click_callback)) };
    }
    fn set_popover_visibility_handler(&self, handler: Arc<dyn Fn(bool) + Send + Sync>) {
        let slot = POPOVER_VISIBILITY_HANDLER.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(handler);
        unsafe { dp_set_popover_visibility_callback(Some(popover_visibility_callback)) };
    }
    fn position_popover_window_raw(&self, raw: usize, _tray: Option<TrayRect>) -> bool {
        unsafe { dp_position_popover(raw) != 0 }
    }
    fn position_popup_window_raw(&self, raw: usize) -> bool {
        let shape = match self.shape_override {
            Some(PopupShape::Plain) => 0,
            Some(PopupShape::Notch) => 1,
            Some(PopupShape::Capsule) => 2,
            None => -1,
        };
        unsafe { dp_position_popup(raw, shape) != 0 }
    }
    fn show_popup_window_raw(&self, raw: usize) -> bool { unsafe { dp_show_popup(raw) != 0 } }
    fn hide_popup_window_raw(&self, raw: usize) -> bool { unsafe { dp_hide_popup(raw) != 0 } }
    fn show_popover_window_raw(&self, raw: usize) -> bool { unsafe { dp_show_popover(raw) != 0 } }
    fn hide_popover_window_raw(&self, raw: usize) -> bool { unsafe { dp_hide_popover(raw) != 0 } }
    fn is_popover_visible_raw(&self, raw: usize) -> Option<bool> {
        Some(unsafe { dp_is_popover_visible(raw) != 0 })
    }

    fn is_tray_click_active(&self) -> bool {
        unsafe { dp_is_tray_click_active() != 0 }
    }

    fn set_popover_pinned_raw(&self, pinned: bool) {
        unsafe { dp_set_popover_pinned(c_int::from(pinned)); }
    }

    fn popup_layout(&self) -> PopupLayout {
        let mut geometry = NativePopupDisplayGeometry::default();
        unsafe { dp_popup_display_geometry(&mut geometry) };
        let layout = resolve_popup_layout(
            self.shape_override,
            detected_popup_shape(geometry.shape),
            geometry.inset,
            geometry.camera,
            self.test_camera,
        );
        let native_shape = match layout.shape {
            PopupShape::Plain => 0,
            PopupShape::Notch => 1,
            PopupShape::Capsule => 2,
        };
        unsafe { dp_record_popup_layout(native_shape, layout.top_inset) };
        layout
    }

    fn tray_icon_png(&self) -> Option<&'static [u8]> {
        Some(include_bytes!("../icons/menu-template.png"))
    }

    fn supports_in_app_updates(&self) -> bool { false }
    fn start_native_updater(&self, auto_download: bool, save_preference: AutomaticUpdatePreferenceSaver) -> bool {
        let slot = AUTOMATIC_UPDATE_PREFERENCE_SAVER.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap() = Some(save_preference);
        let started = unsafe {
            dp_start_native_updater(auto_download.into(), save_automatic_update_preference, report_native_update) != 0
        };
        if !started {
            *slot.lock().unwrap() = None;
        }
        started
    }
    fn check_native_updates(&self) {
        unsafe { dp_check_native_updates() };
    }
    fn set_native_automatic_updates(&self, enabled: bool) {
        unsafe { dp_set_native_automatic_updates(enabled.into()) };
    }
    fn set_native_update_handler(&self, handler: NativeUpdateHandler) {
        *NATIVE_UPDATE_HANDLER.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(handler);
    }
    fn answer_native_update(&self, accept: bool) {
        unsafe { dp_answer_native_update(accept.into()) };
    }
    fn answer_native_update_notice(&self, accept: bool, version: &str, ready: bool) {
        if let Ok(version) = CString::new(version) {
            unsafe { dp_answer_native_update_notice(accept.into(), version.as_ptr(), ready.into()) };
        }
    }
    fn remind_native_update(&self) -> bool {
        unsafe { dp_remind_native_update() != 0 }
    }
    fn supports_popup_capture(&self) -> bool { false }
    fn supports_screen_share_suppression(&self) -> bool {
        true
    }

    fn is_autostart_enabled(&self) -> bool {
        self.allows_system_autostart && unsafe { dp_autostart_enabled() != 0 }
    }
    fn supports_autostart(&self) -> bool {
        self.allows_system_autostart && unsafe { dp_autostart_supported() != 0 }
    }
    fn supports_global_shortcut(&self) -> bool { true }

    fn set_quick_send_shortcut(&self, shortcut: Option<&dearping_core::shortcut::ParsedShortcut>) -> Result<(), String> {
        match shortcut {
            None => {
                unsafe { dp_set_quick_send_shortcut(0, 0, std::ptr::null()) };
                Ok(())
            }
            Some(parsed) => {
                let key_name = CString::new(parsed.key.canonical_name()).map_err(|_| "invalid_shortcut".to_string())?;
                if unsafe { dp_set_quick_send_shortcut(1, parsed.modifier_bits(), key_name.as_ptr()) } != 0 {
                    Ok(())
                } else {
                    Err("shortcut_registration_failed".into())
                }
            }
        }
    }

    fn suspend_quick_send_shortcut(&self) {
        unsafe { dp_suspend_quick_send_shortcut() };
    }

    fn set_quick_send_shortcut_handler(&self, handler: Arc<dyn Fn() + Send + Sync>) {
        let slot = QUICK_SEND_SHORTCUT_HANDLER.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(handler);
        unsafe { dp_set_quick_send_shortcut_callback(Some(quick_send_shortcut_callback)) };
    }

    fn set_autostart_enabled(&self, enabled: bool) -> Result<(), String> {
        if !self.supports_autostart() { return Err("autostart_unavailable".into()); }
        let mut error = [0 as c_char; 2048];
        if unsafe { dp_set_autostart(i32::from(enabled), error.as_mut_ptr(), error.len()) } != 0 {
            Ok(())
        } else {
            Err(native_string(&error))
        }
    }

    fn system_appearance(&self) -> SystemAppearance {
        let mut native = NativeAppearance { red: -1.0, green: -1.0, blue: -1.0, reduce_transparency: 0 };
        unsafe { dp_system_appearance(&mut native) };
        let accent = (native.red >= 0.0).then(|| format!("#{:02X}{:02X}{:02X}",
            (native.red.clamp(0.0, 1.0) * 255.0).round() as u8,
            (native.green.clamp(0.0, 1.0) * 255.0).round() as u8,
            (native.blue.clamp(0.0, 1.0) * 255.0).round() as u8));
        SystemAppearance {
            accent_color: accent,
            // The AppKit view is masked to the shared card's G3 surface; the
            // host must not install a second effect over the transparent canvas.
            window_backdrop: WindowBackdrop::Vibrancy,
            native_window_frame: false,
            reduce_transparency: native.reduce_transparency != 0,
            ..SystemAppearance::default()
        }
    }

    fn system_locale(&self) -> Option<String> {
        let mut buffer = [0 as c_char; 256];
        unsafe { dp_system_locale(buffer.as_mut_ptr(), buffer.len()) };
        let locale = native_string(&buffer);
        (!locale.is_empty()).then_some(locale)
    }

    fn popup_privacy_state(&self) -> PopupPrivacyState {
        let flags = unsafe { dp_popup_privacy_state() };
        PopupPrivacyState { display_mirrored: flags & 1 != 0, sharing_active: flags & 2 != 0 }
    }

    fn is_screen_sharing_or_presenting(&self) -> bool { self.popup_privacy_state().sharing_active }

    fn set_popup_capture_excluded(&self, _raw: usize, enabled: bool) {
        // macOS has no general capture exclusion. Guard the final native panel
        // order against a connected remote viewer when this preference is on.
        unsafe { dp_set_hide_during_remote(i32::from(enabled)); }
    }

    fn open_external_url(&self, url: &str) -> Result<(), String> {
        if !dearping_core::updater::is_trusted_release_page(url) {
            return Err("Only DearPing's HTTPS release page is permitted".into());
        }
        let status = Command::new("/usr/bin/open").args(["--", url]).status()
            .map_err(|e| format!("Open release page: {e}"))?;
        if status.success() { Ok(()) } else { Err(format!("Open release page failed: {status}")) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_dnd_color_uses_shared_design_tokens() {
        assert_eq!(DND_LIGHT_RGB, 0x5856d6);
        assert_eq!(DND_DARK_RGB, 0x7d7aff);
        let fixture = ":root { --color: #A102fE; }";
        assert_eq!(css_rgb(fixture, b":root {", b"--color:"), 0xa102fe);
    }

    #[test]
    fn isolated_profile_cannot_read_or_change_system_autostart() {
        let adapter = MacosPlatformAdapter {
            data_dir: std::env::temp_dir().join("dearping-autostart-isolated-test"),
            allows_system_autostart: false,
            shape_override: None,
            test_camera: None,
        };
        assert!(!adapter.supports_autostart());
        assert!(!adapter.is_autostart_enabled());
        assert_eq!(adapter.set_autostart_enabled(true).unwrap_err(), "autostart_unavailable");
        assert_eq!(adapter.set_autostart_enabled(false).unwrap_err(), "autostart_unavailable");
    }

    #[test]
    fn profile_lock_excludes_duplicates_and_allows_independent_test_data() {
        let root = std::env::temp_dir().join(format!("dearping-mac-lock-{}", std::process::id()));
        let first = acquire_profile_instance(&root).unwrap();
        assert!(acquire_profile_instance(&root).is_err());
        let other = acquire_profile_instance(&root.join("other")).unwrap();
        drop(first);
        let next = acquire_profile_instance(&root).unwrap();
        drop((other, next));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn profile_lock_is_exclusive_across_processes() {
        const CHILD_PATH: &str = "DEARPING_LOCK_TEST_CHILD_PATH";
        if let Some(path) = std::env::var_os(CHILD_PATH) {
            match acquire_profile_instance(Path::new(&path)) {
                Ok(_lock) => return,
                Err(ProfileLockError::AlreadyRunning) => std::process::exit(23),
                Err(error) => panic!("Unexpected child lock failure: {error}"),
            }
        }
        let root = std::env::temp_dir().join(format!("dearping-lock-process-{}", std::process::id()));
        let lock = acquire_profile_instance(&root).unwrap();
        let child = || Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "platform::tests::profile_lock_is_exclusive_across_processes"])
            .env(CHILD_PATH, &root).output().unwrap();
        assert_eq!(child().status.code(), Some(23));
        drop(lock);
        let unlocked = child();
        assert!(unlocked.status.success(), "{}", String::from_utf8_lossy(&unlocked.stderr));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn profile_lock_reports_io_failures_and_rejects_symlinks() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("dearping-lock-errors-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let target = root.join("ordinary-file");
        std::fs::write(&target, b"preserved").unwrap();
        assert!(matches!(acquire_profile_instance(&target), Err(ProfileLockError::Io { .. })));
        let profile = root.join("profile");
        std::fs::create_dir(&profile).unwrap();
        symlink(&target, profile.join(".instance.lock")).unwrap();
        assert!(matches!(acquire_profile_instance(&profile), Err(ProfileLockError::Io { .. })));
        assert_eq!(std::fs::read(&target).unwrap(), b"preserved");
        assert!(same_profile_path(&target, &profile.join(".instance.lock")));
        assert!(!same_profile_path(&root, &profile));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn diagnostic_profile_guard_resolves_parent_aliases_before_first_launch() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("dearping-lock-alias-{}", std::process::id()));
        let support = root.join("Application Support");
        std::fs::create_dir_all(&support).unwrap();
        let alias = root.join("alias");
        symlink(&support, &alias).unwrap();
        let normal = support.join("DearPing");
        assert!(same_profile_path(&alias.join("DearPing"), &normal));
        assert!(same_profile_path(&alias.join("new/../DearPing"), &normal));
        assert!(!same_profile_path(&alias.join("isolated"), &normal));
        assert!(!normal.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shape_overrides_are_explicit_and_unknown_values_use_auto() {
        assert_eq!(display_shape_override(Some("plain")), Some(PopupShape::Plain));
        assert_eq!(display_shape_override(Some("notch")), Some(PopupShape::Notch));
        assert_eq!(display_shape_override(Some("capsule")), Some(PopupShape::Capsule));
        assert_eq!(display_shape_override(Some("auto")), None);
        assert_eq!(display_shape_override(Some("retina")), None);
    }

    #[test]
    fn layout_resolution_supports_auto_capsule_and_env_override() {
        assert_eq!(detected_popup_shape(0), PopupShape::Plain);
        assert_eq!(detected_popup_shape(1), PopupShape::Notch);
        assert_eq!(detected_popup_shape(2), PopupShape::Capsule);
        assert_eq!(detected_popup_shape(-1), PopupShape::Plain);

        let none_cam = NativeCameraGeometry::default();
        let notch_cam = NativeCameraGeometry { width: 185.0, height: 32.0, top: 0.0 };
        let cap_cam = NativeCameraGeometry { width: 120.0, height: 28.0, top: 8.0 };

        // Auto detection on plain, notch, and floating capsule displays preserves real hardware geometry.
        let auto_plain = resolve_popup_layout(None, PopupShape::Plain, 0.0, none_cam, None);
        assert_eq!(auto_plain.shape, PopupShape::Plain);
        assert_eq!((auto_plain.top_inset, auto_plain.camera_width, auto_plain.camera_height), (0.0, 0.0, 0.0));

        let auto_notch = resolve_popup_layout(None, PopupShape::Notch, 37.0, notch_cam, None);
        assert_eq!(auto_notch.shape, PopupShape::Notch);
        assert_eq!((auto_notch.top_inset, auto_notch.camera_width, auto_notch.camera_height, auto_notch.camera_top), (37.0, 185.0, 32.0, 0.0));

        let auto_cap = resolve_popup_layout(None, PopupShape::Capsule, 48.0, cap_cam, None);
        assert_eq!(auto_cap.shape, PopupShape::Capsule);
        assert_eq!((auto_cap.top_inset, auto_cap.camera_width, auto_cap.camera_height, auto_cap.camera_top), (48.0, 120.0, 28.0, 8.0));

        // Explicit env var override simulates 185x32 on plain displays for test harnesses.
        let env_cap = resolve_popup_layout(Some(PopupShape::Capsule), PopupShape::Plain, 0.0, none_cam, None);
        assert_eq!(env_cap.shape, PopupShape::Capsule);
        assert_eq!((env_cap.top_inset, env_cap.camera_width, env_cap.camera_height), (32.0, 185.0, 32.0));
    }

    #[test]
    fn camera_fixture_accepts_only_bounded_explicit_test_geometry() {
        let camera = resolve_test_camera(Some("185,24,8"), true, true, Some(PopupShape::Capsule)).unwrap().unwrap();
        assert_eq!(camera, NativeCameraGeometry { width: 185.0, height: 24.0, top: 8.0 });
        for invalid in ["", "185,24", "185,24,8,0", "NaN,24,8", "185,inf,8", "0,24,8", "521,24,8", "185,0,8", "185,24,-1", "185,48,1"] {
            let error = resolve_test_camera(Some(invalid), true, true, Some(PopupShape::Notch)).unwrap_err();
            assert!(error.starts_with("Invalid DEARPING_TEST_CAMERA"), "{invalid}: {error}");
        }
    }

    #[test]
    fn normal_auto_and_release_profiles_never_read_camera_fixtures() {
        assert_eq!(resolve_test_camera(None, true, false, None).unwrap(), None);
        for (debug, isolated, shape) in [
            (true, true, None),
            (true, true, Some(PopupShape::Plain)),
            (true, false, Some(PopupShape::Capsule)),
            (false, true, Some(PopupShape::Capsule)),
        ] {
            // Gating happens before parsing, so ordinary automatic detection
            // cannot consume even a syntactically valid or invalid fixture.
            let error = resolve_test_camera(Some("not a fixture"), debug, isolated, shape).unwrap_err();
            assert!(error.contains("requires a debug build"));
        }
    }
}
