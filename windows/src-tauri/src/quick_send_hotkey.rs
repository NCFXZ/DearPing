//! Windows global shortcuts use a message-only window on Tauri's UI thread.

use dearping_core::shortcut::{ParsedShortcut, ShortcutKey};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::{
    GetLastError, SetLastError, ERROR_CLASS_ALREADY_EXISTS, ERROR_HOTKEY_NOT_REGISTERED,
    ERROR_SUCCESS, HWND, LPARAM, LRESULT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    VK_BACK, VK_DELETE, VK_DOWN, VK_F1, VK_F10, VK_F11, VK_F12, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6,
    VK_F7, VK_F8, VK_F9, VK_LEFT, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6,
    VK_OEM_7, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_RETURN, VK_RIGHT, VK_SPACE,
    VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, PeekMessageW, PostQuitMessage,
    RegisterClassW, SendMessageW, SetWindowLongPtrW, GWLP_USERDATA, HWND_MESSAGE, MSG, PM_QS_POSTMESSAGE,
    PM_REMOVE, WM_APP, WM_HOTKEY, WM_NCDESTROY, WM_QUIT, WNDCLASSW,
};

const CHANGE_SHORTCUT: u32 = WM_APP + 1;
const MAX_HOTKEY_ID: i32 = 0xbfff;
const SHORTCUT_MODIFIERS: u32 = MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN;

type Handler = Arc<dyn Fn() + Send + Sync>;
type HandlerSlot = Arc<Mutex<Option<Handler>>>;

#[derive(Default)]
pub struct QuickSendHotkey {
    window: AtomicUsize,
    handler: HandlerSlot,
}

impl QuickSendHotkey {
    /// Called once during setup, on the main UI thread that pumps WM_HOTKEY.
    pub fn set_handler(&self, handler: Handler) {
        if !self.supports() {
            match create_message_window(self.handler.clone()) {
                Ok(window) => self.window.store(window as usize, Ordering::Release),
                Err(error) => {
                    eprintln!("Could not initialize the DearPing global shortcut (Win32 {error})");
                    return;
                }
            }
        }
        *self.handler.lock().unwrap() = Some(handler);
    }

    pub fn supports(&self) -> bool {
        self.window.load(Ordering::Acquire) != 0
    }

    pub fn set(&self, shortcut: Option<&ParsedShortcut>) -> Result<(), String> {
        let shortcut = shortcut.copied().map(Shortcut::from);
        // Windows reserves F12 for the debugger, including when no debugger is attached.
        if shortcut.is_some_and(|value| value.key == VK_F12) {
            return Err("shortcut_registration_failed".into());
        }
        let window = self.window.load(Ordering::Acquire) as HWND;
        let changed = if window.is_null() {
            shortcut.is_none()
        } else {
            let (key, modifiers) = shortcut.map_or((0, 0), |value| (value.key, value.modifiers));
            // Tauri's shortcut IPC runs on a worker. Register and unregister on the window's owner
            // thread, synchronously, so the settings transaction can commit or roll back afterward.
            unsafe { SendMessageW(window, CHANGE_SHORTCUT, key.into(), modifiers as LPARAM) != 0 }
        };
        changed.then_some(()).ok_or_else(|| "shortcut_registration_failed".into())
    }

    pub fn suspend(&self) {
        if let Err(error) = self.set(None) {
            eprintln!("Could not suspend the DearPing global shortcut: {error}");
        }
    }

    /// Destroys the test fixture's window on its owning thread. The app releases the registration
    /// in Tauri's exit callback and Windows destroys its message window at process exit.
    #[cfg(test)]
    fn close_test_window(&self) {
        let window = self.window.swap(0, Ordering::AcqRel) as HWND;
        if !window.is_null() {
            unsafe { DestroyWindow(window) };
            self.handler.lock().unwrap().take();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Shortcut {
    key: u16,
    modifiers: u32,
}

impl From<ParsedShortcut> for Shortcut {
    fn from(shortcut: ParsedShortcut) -> Self {
        let mut modifiers = 0;
        if shortcut.control {
            modifiers |= MOD_CONTROL;
        }
        if shortcut.alt {
            modifiers |= MOD_ALT;
        }
        if shortcut.shift {
            modifiers |= MOD_SHIFT;
        }
        if shortcut.meta {
            modifiers |= MOD_WIN;
        }
        Self { key: virtual_key(shortcut.key), modifiers }
    }
}

fn virtual_key(key: ShortcutKey) -> u16 {
    use ShortcutKey::*;
    match key {
        A | B | C | D | E | F | G | H | I | J | K | L | M | N | O | P | Q | R | S | T | U | V
        | W | X | Y | Z | Digit0 | Digit1 | Digit2 | Digit3 | Digit4 | Digit5 | Digit6 | Digit7
        | Digit8 | Digit9 => u16::from(key.canonical_name().as_bytes()[0]),
        F1 => VK_F1,
        F2 => VK_F2,
        F3 => VK_F3,
        F4 => VK_F4,
        F5 => VK_F5,
        F6 => VK_F6,
        F7 => VK_F7,
        F8 => VK_F8,
        F9 => VK_F9,
        F10 => VK_F10,
        F11 => VK_F11,
        F12 => VK_F12,
        Space => VK_SPACE,
        Tab => VK_TAB,
        Enter => VK_RETURN,
        Backspace => VK_BACK,
        Delete => VK_DELETE,
        Up => VK_UP,
        Down => VK_DOWN,
        Left => VK_LEFT,
        Right => VK_RIGHT,
        Minus => VK_OEM_MINUS,
        Equal => VK_OEM_PLUS,
        BracketLeft => VK_OEM_4,
        BracketRight => VK_OEM_6,
        Backslash => VK_OEM_5,
        Semicolon => VK_OEM_1,
        Quote => VK_OEM_7,
        Comma => VK_OEM_COMMA,
        Period => VK_OEM_PERIOD,
        Slash => VK_OEM_2,
        Backquote => VK_OEM_3,
    }
}

#[derive(Clone, Copy)]
struct Registration {
    id: i32,
    shortcut: Shortcut,
}

struct HotkeyWindow {
    current: Cell<Option<Registration>>,
    last_id: Cell<i32>,
    handler: HandlerSlot,
}

impl HotkeyWindow {
    fn change(&self, window: HWND, shortcut: Option<Shortcut>) -> bool {
        let previous = self.current.get();
        if previous.map(|value| value.shortcut) == shortcut {
            return true;
        }
        let next = match shortcut {
            Some(shortcut) => {
                let last_id = self.last_id.get();
                let id = if last_id == MAX_HOTKEY_ID {
                    discard_queued_shortcuts(window);
                    1
                } else {
                    last_id + 1
                };
                if unsafe {
                    RegisterHotKey(window, id, shortcut.modifiers | MOD_NOREPEAT, shortcut.key.into())
                } == 0 {
                    let error = unsafe { GetLastError() };
                    eprintln!("Could not register the DearPing global shortcut (Win32 {error})");
                    return false;
                }
                self.last_id.set(id);
                Some(Registration { id, shortcut })
            }
            None => None,
        };

        // Keep the old binding if Windows refuses the new one. A successfully registered new
        // binding gets its own ID even when it uses a recently cleared combination.
        if let Some(previous) = previous {
            if !unregister(window, previous.id) {
                if let Some(next) = next {
                    unregister(window, next.id);
                }
                return false;
            }
        }
        self.current.set(next);
        true
    }

    fn matches(&self, id: WPARAM, keys: LPARAM) -> bool {
        let keys = keys as u32;
        self.current.get().is_some_and(|current| {
            id == current.id as WPARAM
                && (keys >> 16) == u32::from(current.shortcut.key)
                && (keys & SHORTCUT_MODIFIERS) == current.shortcut.modifiers
        })
    }
}

fn unregister(window: HWND, id: i32) -> bool {
    if unsafe { UnregisterHotKey(window, id) } != 0 {
        return true;
    }
    let error = unsafe { GetLastError() };
    if error == ERROR_HOTKEY_NOT_REGISTERED {
        return true;
    }
    eprintln!("Could not unregister the DearPing global shortcut (Win32 {error})");
    false
}

/// The per-window ID range is finite. Drain old WM_HOTKEY messages before it can wrap back
/// to an ID still in the queue. The binding currently registered has the last ID in the range.
fn discard_queued_shortcuts(window: HWND) {
    let mut message: MSG = unsafe { std::mem::zeroed() };
    unsafe {
        while PeekMessageW(&mut message, window, WM_HOTKEY, WM_HOTKEY, PM_REMOVE | PM_QS_POSTMESSAGE) != 0 {
            if message.message == WM_QUIT {
                PostQuitMessage(message.wParam as i32);
                break;
            }
        }
    }
}

fn create_message_window(handler: HandlerSlot) -> Result<HWND, u32> {
    let name: Vec<u16> = "DearPingQuickSendHotkey\0".encode_utf16().collect();
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(window_proc),
            lpszClassName: name.as_ptr(),
            ..std::mem::zeroed()
        };
        if RegisterClassW(&class) == 0 {
            let error = GetLastError();
            if error != ERROR_CLASS_ALREADY_EXISTS {
                return Err(error);
            }
        }
        let window = CreateWindowExW(
            0, name.as_ptr(), std::ptr::null(), 0, 0, 0, 0, 0,
            HWND_MESSAGE, std::ptr::null_mut(), instance, std::ptr::null(),
        );
        if window.is_null() {
            return Err(GetLastError());
        }
        let state = Box::into_raw(Box::new(HotkeyWindow {
            current: Cell::new(None),
            last_id: Cell::new(0),
            handler,
        }));
        SetLastError(ERROR_SUCCESS);
        if SetWindowLongPtrW(window, GWLP_USERDATA, state as isize) == 0 {
            let error = GetLastError();
            if error != ERROR_SUCCESS {
                drop(Box::from_raw(state));
                DestroyWindow(window);
                return Err(error);
            }
        }
        Ok(window)
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // The window owner installs this pointer after creation and drops it at WM_NCDESTROY.
    let raw = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut HotkeyWindow;
    let Some(state) = raw.as_ref() else {
        return DefWindowProcW(window, message, wparam, lparam);
    };
    match message {
        CHANGE_SHORTCUT => {
            let shortcut = (wparam != 0).then_some(Shortcut {
                key: wparam as u16,
                modifiers: lparam as u32 & SHORTCUT_MODIFIERS,
            });
            state.change(window, shortcut) as LRESULT
        }
        WM_HOTKEY => {
            if state.matches(wparam, lparam) {
                let handler = state.handler.lock().ok().and_then(|handler| handler.clone());
                if let Some(handler) = handler {
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handler())).is_err() {
                        eprintln!("DearPing quick-send shortcut callback panicked");
                    }
                }
            }
            0
        }
        WM_NCDESTROY => {
            state.change(window, None);
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            drop(Box::from_raw(raw));
            DefWindowProcW(window, message, wparam, lparam)
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dearping_core::shortcut::{parse_shortcut, DEFAULT_QUICK_SEND_SHORTCUT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, IsWindow, PostMessageW};

    struct TestHotkey(QuickSendHotkey);

    impl TestHotkey {
        fn new(handler: Handler) -> Self {
            let hotkey = QuickSendHotkey::default();
            hotkey.set_handler(handler);
            assert!(hotkey.supports());
            Self(hotkey)
        }

        fn window(&self) -> HWND {
            self.0.window.load(Ordering::Acquire) as HWND
        }

        fn registration(&self) -> Registration {
            unsafe {
                let state = GetWindowLongPtrW(self.window(), GWLP_USERDATA) as *const HotkeyWindow;
                (*state).current.get().unwrap()
            }
        }
    }

    impl Drop for TestHotkey {
        fn drop(&mut self) {
            self.0.close_test_window();
        }
    }

    fn post(window: HWND, binding: Registration) {
        let keys = (u32::from(binding.shortcut.key) << 16) | binding.shortcut.modifiers;
        assert_ne!(unsafe { PostMessageW(window, WM_HOTKEY, binding.id as WPARAM, keys as LPARAM) }, 0);
    }

    fn dispatch_pending(window: HWND) {
        let mut message: MSG = unsafe { std::mem::zeroed() };
        unsafe {
            while PeekMessageW(&mut message, window, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
        }
    }

    #[test]
    fn converts_shared_shortcut_names_to_win32_virtual_keys() {
        for (input, key, modifiers) in [
            ("Control+Shift+Space", VK_SPACE, MOD_CONTROL | MOD_SHIFT),
            ("Alt+F2", VK_F2, MOD_ALT),
            ("Win+Control+8", u16::from(b'8'), MOD_WIN | MOD_CONTROL),
            ("Control+Alt+Semicolon", VK_OEM_1, MOD_CONTROL | MOD_ALT),
        ] {
            let shortcut = Shortcut::from(parse_shortcut(input).unwrap().unwrap());
            assert_eq!(shortcut.key, key);
            assert_eq!(shortcut.modifiers, modifiers);
        }
    }

    #[test]
    #[ignore = "requires permission to register a global hotkey in the interactive Windows desktop"]
    fn win32_registers_the_default_control_shift_space() {
        let hotkey = TestHotkey::new(Arc::new(|| {}));
        let shortcut = parse_shortcut(DEFAULT_QUICK_SEND_SHORTCUT).unwrap().unwrap();
        hotkey.0.set(Some(&shortcut)).unwrap();
        assert_eq!(hotkey.registration().shortcut.key, VK_SPACE);
        assert_eq!(hotkey.registration().shortcut.modifiers, MOD_CONTROL | MOD_SHIFT);
    }

    #[test]
    #[ignore = "requires permission to register a global hotkey in the interactive Windows desktop"]
    fn win32_replacement_conflicts_and_queued_messages_respect_registration_lifetime() {
        let count = Arc::new(AtomicUsize::new(0));
        let counter = count.clone();
        let hotkey = TestHotkey::new(Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        }));
        let competing_window = TestHotkey::new(Arc::new(|| {}));
        let candidates = [ShortcutKey::F6, ShortcutKey::F7, ShortcutKey::F8, ShortcutKey::F9, ShortcutKey::F10, ShortcutKey::F11]
            .map(|key| ParsedShortcut { control: true, alt: true, shift: true, meta: false, key });
        let mut available = candidates.iter();
        let first = available.find(|value| hotkey.0.set(Some(value)).is_ok()).expect("initial Win32 hotkey");
        let reserved = available.find(|value| competing_window.0.set(Some(value)).is_ok()).expect("competing Win32 hotkey");

        let window = hotkey.window();
        let initial = hotkey.registration();
        post(window, initial);
        hotkey.0.set(Some(first)).unwrap();
        assert_eq!(hotkey.registration().id, initial.id);
        assert_eq!(hotkey.0.set(Some(reserved)).unwrap_err(), "shortcut_registration_failed");
        assert_eq!(hotkey.registration().id, initial.id);
        dispatch_pending(window);
        assert_eq!(count.load(Ordering::Relaxed), 1);

        post(window, initial);
        let replacement = available.find(|value| hotkey.0.set(Some(value)).is_ok()).expect("replacement Win32 hotkey");
        let replaced = hotkey.registration();
        assert_ne!(replaced.id, initial.id);
        dispatch_pending(window);
        assert_eq!(count.load(Ordering::Relaxed), 1);

        post(window, replaced);
        hotkey.0.suspend();
        hotkey.0.set(Some(replacement)).unwrap();
        let resumed = hotkey.registration();
        assert_ne!(resumed.id, replaced.id);
        dispatch_pending(window);
        assert_eq!(count.load(Ordering::Relaxed), 1);

        post(window, resumed);
        hotkey.0.set(None).unwrap();
        dispatch_pending(window);
        assert_eq!(count.load(Ordering::Relaxed), 1);
        hotkey.0.set(Some(replacement)).unwrap();
        post(window, hotkey.registration());
        dispatch_pending(window);
        assert_eq!(count.load(Ordering::Relaxed), 2);

        let wrap = Registration { id: 1, shortcut: hotkey.registration().shortcut };
        hotkey.0.set(None).unwrap();
        unsafe {
            let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *const HotkeyWindow;
            (*state).last_id.set(MAX_HOTKEY_ID);
        }
        post(window, wrap);
        hotkey.0.set(Some(replacement)).unwrap();
        assert_eq!(hotkey.registration().id, wrap.id);
        dispatch_pending(window);
        assert_eq!(count.load(Ordering::Relaxed), 2);

        hotkey.0.close_test_window();
        assert_eq!(unsafe { IsWindow(window) }, 0);
        competing_window.0.set(Some(replacement)).unwrap();
    }
}
