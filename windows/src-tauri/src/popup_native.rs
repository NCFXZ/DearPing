//! Win32 input for the plain-screen notification shell.
//!
//! The shared UI draws the notification inside a transparent canvas (520×224 logical px). As on
//! macOS, only the visible shell and an open snooze menu take mouse input; the rest of the canvas
//! passes clicks and drags to the windows below. A background sampler reports the cursor and every
//! mouse-down in canvas coordinates, so hover, click-to-expand and outside-click collapse keep
//! working while the cursor is over other applications. While the surface is visible a low-level
//! mouse hook counts presses, so taps shorter than one sample are not missed (the Mac build uses a
//! global event monitor for the same purpose). It never acknowledges, snoozes or hides a
//! notification itself.

use dearping_core::platform::{PopupInputFrame, PopupInputRect, PopupInputRegion};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Devices::Display::{
    GetDisplayConfigBufferSizes, QueryDisplayConfig, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    QDC_ONLY_ACTIVE_PATHS,
};
use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetClientRect, GetCursorPos, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, PeekMessageW,
    PostThreadMessageW, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowsHookExW, UnhookWindowsHookEx,
    GWL_EXSTYLE, HC_ACTION, HHOOK, LWA_ALPHA, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, SM_CMONITORS, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WH_MOUSE_LL, WM_APP, WM_LBUTTONDOWN, WM_MBUTTONDOWN,
    WM_RBUTTONDOWN, WM_XBUTTONDOWN, WS_EX_LAYERED, WS_EX_TRANSPARENT,
};

type PointerHandler = Arc<dyn Fn(f64, f64, bool) + Send + Sync>;
type DisplayHandler = Arc<dyn Fn() + Send + Sync>;

/// One display refresh: routing must flip before a deliberate click lands on the shell.
const SAMPLE_INTERVAL: Duration = Duration::from_millis(16);
const DISPLAY_CHECK_INTERVAL: Duration = Duration::from_millis(500);
/// Bit 31 of `DISPLAYCONFIG_PATH_INFO::flags`.
const DISPLAYCONFIG_PATH_ACTIVE: u32 = 0x1;
/// Thread messages for the press watcher: install / remove the low-level mouse hook.
const WATCH_PRESSES: u32 = WM_APP + 1;
const UNWATCH_PRESSES: u32 = WM_APP + 2;

#[derive(Default)]
struct State {
    hwnd: usize,
    visible: bool,
    /// Bumped whenever the notification surface is shown from hidden.
    session: u64,
    region: Option<PopupInputRegion>,
    pointer: Option<PointerHandler>,
    click: Option<PointerHandler>,
    display: Option<DisplayHandler>,
}

struct Snapshot {
    hwnd: HWND,
    session: u64,
    /// Presses counted by the hook (meaningful only while `hooked`) and where the latest one landed.
    presses: u64,
    press_point: POINT,
    hooked: bool,
    region: Option<PopupInputRegion>,
    pointer: Option<PointerHandler>,
    click: Option<PointerHandler>,
    display: Option<DisplayHandler>,
}

pub struct PopupInput {
    state: Mutex<State>,
    wake: Condvar,
    /// Whether the sampler thread is running; without it the shell must keep its input.
    worker: OnceLock<bool>,
    /// Thread that owns the low-level mouse hook (0 when it could not start).
    watcher: OnceLock<u32>,
    hooked: AtomicBool,
    presses: AtomicU64,
    /// Physical screen coordinates of the latest press, packed as `x << 32 | y`.
    press_point: AtomicU64,
}

pub fn popup_input() -> &'static PopupInput {
    static INPUT: OnceLock<PopupInput> = OnceLock::new();
    INPUT.get_or_init(|| PopupInput { state: Mutex::new(State::default()), wake: Condvar::new(), worker: OnceLock::new(),
        watcher: OnceLock::new(), hooked: AtomicBool::new(false), presses: AtomicU64::new(0), press_point: AtomicU64::new(0) })
}

impl PopupInput {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn set_pointer_handler(&self, handler: PointerHandler) { self.lock().pointer = Some(handler); }
    pub fn set_click_handler(&self, handler: PointerHandler) { self.lock().click = Some(handler); }
    pub fn set_display_handler(&self, handler: DisplayHandler) { self.lock().display = Some(handler); }

    pub fn shown(&'static self, hwnd: HWND) {
        {
            let mut state = self.lock();
            if !state.visible || state.hwnd != hwnd as usize { state.session = state.session.wrapping_add(1); }
            state.hwnd = hwnd as usize;
            state.visible = true;
        }
        let sampling = *self.worker.get_or_init(|| std::thread::Builder::new()
            .name("dearping-popup-input".into()).spawn(move || self.run()).is_ok());
        // Without sampling nothing would turn input back on: keep the 1.0.0 behavior instead.
        if !sampling { set_click_through(hwnd, false); }
        self.post_to_watcher(WATCH_PRESSES);
        self.wake.notify_all();
    }

    /// New surfaces start click-through only when the sampler can route input back to the shell.
    pub fn default_click_through(&self) -> bool { self.worker.get().copied().unwrap_or(true) }

    pub fn hidden(&'static self) {
        let mut state = self.lock();
        state.visible = false;
        state.region = None;
        drop(state);
        self.post_to_watcher(UNWATCH_PRESSES);
        self.wake.notify_all();
    }

    /// Geometry is meaningful only for the surface currently on screen.
    pub fn set_region(&self, region: &PopupInputRegion) {
        let mut state = self.lock();
        state.region = (state.visible && (region.frame.is_some() || region.menu.is_some())).then(|| region.clone());
    }

    fn post_to_watcher(&'static self, message: u32) {
        let thread = *self.watcher.get_or_init(|| {
            if message != WATCH_PRESSES { return 0; }
            let (ready, started) = std::sync::mpsc::channel();
            let spawned = std::thread::Builder::new().name("dearping-popup-presses".into())
                .spawn(move || self.watch_presses(ready));
            if spawned.is_err() { return 0; }
            started.recv().unwrap_or(0)
        });
        if thread != 0 { unsafe { PostThreadMessageW(thread, message, 0, 0); } }
    }

    /// Owns the hook: low-level hooks run on the installing thread's message loop.
    fn watch_presses(&self, ready: std::sync::mpsc::Sender<u32>) {
        let mut message: MSG = unsafe { std::mem::zeroed() };
        // Creates the thread's message queue before anyone can post to it.
        unsafe { PeekMessageW(&mut message, std::ptr::null_mut(), WM_APP, WM_APP, PM_NOREMOVE); }
        let _ = ready.send(unsafe { GetCurrentThreadId() });
        let mut hook: HHOOK = std::ptr::null_mut();
        while unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
            match message.message {
                WATCH_PRESSES if hook.is_null() => {
                    hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(count_press), GetModuleHandleW(std::ptr::null()), 0) };
                    self.hooked.store(!hook.is_null(), Ordering::SeqCst);
                }
                UNWATCH_PRESSES if !hook.is_null() => {
                    self.hooked.store(false, Ordering::SeqCst);
                    unsafe { UnhookWindowsHookEx(hook); }
                    hook = std::ptr::null_mut();
                }
                _ => {}
            }
        }
    }

    fn note_press(&self, point: POINT) {
        self.press_point.store((u64::from(point.x as u32) << 32) | u64::from(point.y as u32), Ordering::SeqCst);
        self.presses.fetch_add(1, Ordering::SeqCst);
        self.wake.notify_all();
    }

    fn run(&'static self) {
        let mut sampler = Sampler::default();
        loop {
            let snapshot = {
                let mut state = self.lock();
                loop {
                    if state.visible && state.hwnd != 0 { break; }
                    if sampler.session.take().is_some() {
                        // Like the Mac panel, a hidden surface is always reported as "outside".
                        let pointer = state.pointer.clone();
                        drop(state);
                        if let Some(pointer) = pointer { pointer(0.0, 0.0, false); }
                        state = self.lock();
                        continue;
                    }
                    state = self.wake.wait(state).unwrap_or_else(|poisoned| poisoned.into_inner());
                }
                let hooked = self.hooked.load(Ordering::SeqCst);
                let presses = self.presses.load(Ordering::SeqCst);
                let packed = self.press_point.load(Ordering::SeqCst);
                let press_point = POINT { x: (packed >> 32) as u32 as i32, y: packed as u32 as i32 };
                Snapshot { hwnd: state.hwnd as HWND, session: state.session, presses, press_point, hooked,
                    region: state.region.clone(),
                    pointer: state.pointer.clone(), click: state.click.clone(), display: state.display.clone() }
            };
            // No lock is held here: style changes synchronously reach the UI thread.
            sampler.sample(&snapshot);
            let state = self.lock();
            if state.visible {
                let _ = self.wake.wait_timeout(state, SAMPLE_INTERVAL);
            }
        }
    }
}

/// Runs for every mouse event system-wide while the notification is visible: count and return.
unsafe extern "system" fn count_press(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lparam != 0
        && matches!(wparam as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) {
        popup_input().note_press((*(lparam as *const MSLLHOOKSTRUCT)).pt);
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

#[derive(Default)]
struct Sampler {
    session: Option<u64>,
    buttons_down: bool,
    seen_presses: u64,
    /// A press that started on the visible shell keeps input until release.
    owns_drag: bool,
    /// A press that started elsewhere keeps passing through, even across the shell.
    external_drag: bool,
    last_pointer: Option<(f64, f64, bool)>,
    display_signature: Option<DisplaySignature>,
    display_checked: Option<Instant>,
}

impl Sampler {
    fn sample(&mut self, s: &Snapshot) {
        let buttons = any_mouse_button_down();
        if self.session != Some(s.session) {
            *self = Sampler { session: Some(s.session), buttons_down: buttons, external_drag: buttons, seen_presses: s.presses,
                display_signature: self.display_signature, display_checked: self.display_checked, ..Sampler::default() };
        }
        let Some(canvas) = canvas_geometry(s.hwnd) else { return; };
        let mut cursor = POINT { x: 0, y: 0 };
        // Fails on the secure desktop (UAC, lock screen); keep the previous routing.
        if unsafe { GetCursorPos(&mut cursor) } == 0 { return; }
        let locate = |point: POINT| {
            let x = f64::from(point.x - canvas.origin.x) / canvas.scale;
            let y = f64::from(point.y - canvas.origin.y) / canvas.scale;
            let inside_window = x >= 0.0 && y >= 0.0 && x < canvas.width && y < canvas.height;
            let over_shell = inside_window && s.region.as_ref().is_some_and(|region| region_contains(region, x, y));
            (x, y, inside_window, over_shell)
        };
        let (x, y, inside_window, over_shell) = locate(cursor);
        let click_through = is_click_through(s.hwnd);

        // The hook sees taps shorter than a sample; polling covers the time before it is installed.
        let press = if s.hooked { (s.presses != self.seen_presses).then_some(s.press_point) }
            else { (buttons && !self.buttons_down).then_some(cursor) };
        self.seen_presses = s.presses;
        if let Some(point) = press {
            let (px, py, press_inside, press_over_shell) = locate(point);
            self.owns_drag = !click_through && press_over_shell;
            self.external_drag = !self.owns_drag;
            if let Some(click) = &s.click { click(px, py, press_inside); }
        }
        if !buttons {
            self.owns_drag = false;
            self.external_drag = false;
        }
        self.buttons_down = buttons;

        let capture = self.owns_drag || (!self.external_drag && over_shell);
        if capture == click_through { set_click_through(s.hwnd, !capture); }

        let sample = (x, y, inside_window);
        if self.last_pointer != Some(sample) {
            self.last_pointer = Some(sample);
            if let Some(pointer) = &s.pointer { pointer(x, y, inside_window); }
        }

        if self.display_checked.is_none_or(|at| at.elapsed() >= DISPLAY_CHECK_INTERVAL) {
            self.display_checked = Some(Instant::now());
            let signature = display_signature();
            if self.display_signature.is_some_and(|previous| previous != signature) {
                if let Some(display) = &s.display { display(); }
            }
            self.display_signature = Some(signature);
        }
    }
}

struct Canvas {
    origin: POINT,
    scale: f64,
    width: f64,
    height: f64,
}

fn canvas_geometry(hwnd: HWND) -> Option<Canvas> {
    let mut origin = POINT { x: 0, y: 0 };
    let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe {
        if ClientToScreen(hwnd, &mut origin) == 0 || GetClientRect(hwnd, &mut client) == 0 { return None; }
        let dpi = GetDpiForWindow(hwnd);
        let scale = if dpi == 0 { 1.0 } else { f64::from(dpi) / 96.0 };
        Some(Canvas { origin, scale, width: f64::from(client.right) / scale, height: f64::from(client.bottom) / scale })
    }
}

fn any_mouse_button_down() -> bool {
    // Physical button state, independent of which window owns the press.
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|&key| unsafe { GetAsyncKeyState(i32::from(key)) } < 0)
}

pub fn is_click_through(hwnd: HWND) -> bool {
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    ex & (WS_EX_LAYERED | WS_EX_TRANSPARENT) == WS_EX_LAYERED | WS_EX_TRANSPARENT
}

/// Layered + transparent windows pass every mouse message to the window below. Layering stays on
/// for the whole lifetime of the surface so routing changes never trigger a repaint.
pub fn set_click_through(hwnd: HWND, enabled: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let next = if enabled { ex | WS_EX_LAYERED | WS_EX_TRANSPARENT } else { (ex | WS_EX_LAYERED) & !WS_EX_TRANSPARENT };
        if next != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
            if ex & WS_EX_LAYERED == 0 { SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA); }
        }
    }
}

pub fn region_contains(region: &PopupInputRegion, x: f64, y: f64) -> bool {
    region.frame.as_ref().is_some_and(|frame| frame_contains(frame, x, y))
        || region.menu.as_ref().is_some_and(|menu| rect_contains(menu, x, y))
}

fn rect_contains(rect: &PopupInputRect, x: f64, y: f64) -> bool {
    x >= rect.left && y >= rect.top && x <= rect.left + rect.width && y <= rect.top + rect.height
}

/// Same silhouette as the native macOS path: a rounded rectangle for floating shells, otherwise a
/// top-attached shell with rounded bottom corners (its thin concave top ears are not clickable).
fn frame_contains(frame: &PopupInputFrame, x: f64, y: f64) -> bool {
    let (left, top, width, height) = (frame.left, frame.top, frame.width, frame.height);
    if !(width > 0.0 && height > 0.0) || x < left || y < top || x > left + width || y > top + height { return false; }
    let (top_radius, bottom_radius) = if frame.rounded {
        let radius = frame.bottom_radius.max(0.0).min(width / 2.0).min(height / 2.0);
        (radius, radius)
    } else {
        let scale = (height / (frame.top_radius.max(0.0) + frame.bottom_radius.max(0.0)).max(1.0)).min(1.0);
        (0.0, (frame.bottom_radius.max(0.0) * scale).min(width / 2.0))
    };
    let corner = |radius: f64, cx: f64, cy: f64| {
        let (dx, dy) = (x - cx, y - cy);
        dx * dx + dy * dy <= radius * radius
    };
    let right = left + width;
    let bottom = top + height;
    if top_radius > 0.0 && y < top + top_radius {
        if x < left + top_radius { return corner(top_radius, left + top_radius, top + top_radius); }
        if x > right - top_radius { return corner(top_radius, right - top_radius, top + top_radius); }
    }
    if bottom_radius > 0.0 && y > bottom - bottom_radius {
        if x < left + bottom_radius { return corner(bottom_radius, left + bottom_radius, bottom - bottom_radius); }
        if x > right - bottom_radius { return corner(bottom_radius, right - bottom_radius, bottom - bottom_radius); }
    }
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DisplaySignature {
    monitors: i32,
    primary: (i32, i32, i32, i32),
    virtual_screen: (i32, i32, i32, i32),
    mirrored: bool,
}

fn display_signature() -> DisplaySignature {
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let primary = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let rect = if GetMonitorInfoW(primary, &mut info) != 0 { info.rcMonitor } else { RECT { left: 0, top: 0, right: 0, bottom: 0 } };
        DisplaySignature {
            monitors: GetSystemMetrics(SM_CMONITORS),
            primary: (rect.left, rect.top, rect.right, rect.bottom),
            virtual_screen: (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)),
            mirrored: displays_mirrored(),
        }
    }
}

/// Duplicate ("clone") topology: one desktop source drives several active targets. Plain extended
/// desktops have one target per source and are not treated as mirroring.
pub fn displays_mirrored() -> bool {
    for _ in 0..4 {
        let (mut path_count, mut mode_count) = (0u32, 0u32);
        if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) } != ERROR_SUCCESS {
            return false;
        }
        let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = vec![unsafe { std::mem::zeroed() }; path_count as usize];
        let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = vec![unsafe { std::mem::zeroed() }; mode_count as usize];
        let status = unsafe {
            QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut path_count, paths.as_mut_ptr(), &mut mode_count,
                modes.as_mut_ptr(), std::ptr::null_mut())
        };
        if status == ERROR_INSUFFICIENT_BUFFER { continue; } // Topology changed between the two calls.
        if status != ERROR_SUCCESS { return false; }
        paths.truncate(path_count as usize);
        let sources: Vec<(u32, i32, u32)> = paths.iter()
            .filter(|path| path.flags & DISPLAYCONFIG_PATH_ACTIVE != 0)
            .map(|path| (path.sourceInfo.adapterId.LowPart, path.sourceInfo.adapterId.HighPart, path.sourceInfo.id))
            .collect();
        return shares_a_source(&sources);
    }
    false
}

fn shares_a_source(sources: &[(u32, i32, u32)]) -> bool {
    sources.iter().enumerate().any(|(index, source)| sources[index + 1..].contains(source))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notch(left: f64, width: f64, height: f64) -> PopupInputRegion {
        PopupInputRegion { frame: Some(PopupInputFrame { left, top: 0.0, width, height,
            top_radius: 12.0, bottom_radius: 22.0, rounded: false }), menu: None }
    }

    #[test]
    fn only_the_visible_shell_and_open_menu_take_input() {
        // Compact plain shell: 200×38 centered in the 520×224 canvas.
        let compact = notch(160.0, 200.0, 38.0);
        assert!(region_contains(&compact, 260.0, 20.0));
        assert!(region_contains(&compact, 161.0, 1.0), "top corners stay attached to the screen edge");
        assert!(!region_contains(&compact, 161.0, 37.0), "rounded bottom corner passes through");
        assert!(!region_contains(&compact, 100.0, 20.0));
        assert!(!region_contains(&compact, 260.0, 120.0), "transparent canvas below the shell passes through");
        let mut expanded = notch(61.0, 398.0, 156.0);
        expanded.menu = Some(PopupInputRect { left: 330.0, top: 140.0, width: 120.0, height: 70.0 });
        assert!(region_contains(&expanded, 400.0, 200.0), "snooze menu below the shell is interactive");
        assert!(!region_contains(&expanded, 20.0, 200.0));
        assert!(!region_contains(&PopupInputRegion::default(), 260.0, 20.0));
    }

    #[test]
    fn rounded_frames_clip_all_four_corners() {
        let rounded = PopupInputRegion { frame: Some(PopupInputFrame { left: 100.0, top: 12.0, width: 200.0,
            height: 40.0, top_radius: 0.0, bottom_radius: 20.0, rounded: true }), menu: None };
        assert!(region_contains(&rounded, 200.0, 30.0));
        assert!(!region_contains(&rounded, 101.0, 13.0));
        assert!(!region_contains(&rounded, 299.0, 51.0));
        let degenerate = PopupInputRegion { frame: Some(PopupInputFrame { left: 0.0, top: 0.0, width: 0.0,
            height: 10.0, top_radius: 0.0, bottom_radius: 0.0, rounded: false }), menu: None };
        assert!(!region_contains(&degenerate, 0.0, 5.0));
    }

    #[test]
    fn mirroring_means_one_source_on_several_targets() {
        assert!(!shares_a_source(&[]));
        assert!(!shares_a_source(&[(1, 0, 0)]));
        assert!(!shares_a_source(&[(1, 0, 0), (1, 0, 1)]), "extended desktop");
        assert!(shares_a_source(&[(1, 0, 0), (1, 0, 0)]), "duplicate");
        assert!(shares_a_source(&[(1, 0, 0), (2, 0, 1), (2, 0, 1)]), "extend plus duplicate");
        assert!(!shares_a_source(&[(1, 0, 0), (2, 0, 0)]), "same source index on different adapters");
    }

    #[test]
    fn current_display_topology_can_be_queried() {
        let signature = display_signature();
        assert!(signature.monitors >= 1);
        assert_eq!(signature.mirrored, displays_mirrored());
    }
}
