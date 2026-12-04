pub mod commands;
mod updates;

use commands::{ClientSnapshot, SharedAppState};
use dearping_core::domain::{AppLanguage, AppStateSnapshot, PopupPayload, PreferencesPatch, ThemeMode, UpdateState, UpdateStatusInfo};
use dearping_core::platform::{PlatformAdapter, TrayRect, WindowBackdrop, WindowPosition};
use dearping_core::service::{DearPingService, ServiceEvent};
use dearping_core::storage::{JsonFileStore, StateStore};
use dearping_core::sync::SyncTransport;
use dearping_core::sync::mqtt::MqttSyncTransport;
use dearping_core::updater::{check_github_latest_release, download_verified_release_asset, VerifiedUpdate};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::{Effect, EffectState, EffectsBuilder};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewWindow, WindowEvent};
use tokio::sync::mpsc;

pub const EVENT_STATE_CHANGED: &str = "dearping://state";
pub const EVENT_POPUP_TRIGGERED: &str = "dearping://popup";
pub const EVENT_POPUP_DISMISSED: &str = "dearping://popup-dismiss";
pub const EVENT_POPUP_LAYOUT: &str = "dearping://popup-layout";
pub const EVENT_POPUP_COLLAPSE: &str = "dearping://popup-collapse";
pub const EVENT_POPUP_CLICK: &str = "dearping://popup-click";
pub const EVENT_POPUP_POINTER: &str = "dearping://popup-pointer";
pub const EVENT_PREPARE_QUIT: &str = "dearping://prepare-quit";
pub const EVENT_OPEN_SETTINGS: &str = "dearping://open-settings";
pub const EVENT_POPOVER_VISIBILITY: &str = "dearping://popover-visibility";
pub const EVENT_POPUP_QUICK_SEND: &str = "dearping://popup-quick-send";

static POPUP_VISIBLE: AtomicBool = AtomicBool::new(false);
static POPUP_PRESENTATION: AtomicU64 = AtomicU64::new(0);
static POPUP_WARMED: AtomicBool = AtomicBool::new(false);
static UPDATE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static VERIFIED_UPDATE: Mutex<Option<VerifiedUpdate>> = Mutex::new(None);

struct UpdateOperation;

impl UpdateOperation {
    fn begin() -> Option<Self> {
        UPDATE_IN_FLIGHT.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).ok()?;
        Some(Self)
    }
}

impl Drop for UpdateOperation {
    fn drop(&mut self) { UPDATE_IN_FLIGHT.store(false, Ordering::SeqCst); }
}

#[derive(Clone, Copy, serde::Serialize)]
pub struct QuickSendState {
    revision: u64,
    open: bool,
}

impl QuickSendState {
    fn set_open(&mut self, open: bool) -> Self {
        if self.open != open {
            self.revision += 1;
            self.open = open;
        }
        *self
    }

    fn is_open_at(self, revision: u64) -> bool {
        self.open && self.revision == revision
    }

    fn close_if_current(&mut self, revision: u64) {
        if self.is_open_at(revision) {
            self.set_open(false);
        }
    }
}

static QUICK_SEND: Mutex<QuickSendState> = Mutex::new(QuickSendState { revision: 0, open: false });

#[derive(Clone, serde::Serialize)]
struct PopupPointer {
    x: f64,
    y: f64,
    inside_window: bool,
}

/// A completion belongs to this quit request, never an earlier notification close.
#[derive(Default)]
struct QuitState {
    token: AtomicU64,
    ready: AtomicBool,
}
impl QuitState {
    fn request(&self) -> Option<u64> {
        self.token.compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst).ok().map(|_| 1)
    }
    fn complete(&self, token: u64) -> bool {
        if token == 0 || self.token.load(Ordering::SeqCst) != token { return false; }
        !self.ready.swap(true, Ordering::SeqCst)
    }
}

/// macOS always uses the reference notification. Other hosts opt in with a plain or
/// camera-aware layout, which the shared UI animates and times exactly like macOS.
pub(crate) fn uses_reference_popup(adapter: &dyn PlatformAdapter) -> bool {
    adapter.platform_name() == "macos" || adapter.popup_layout().uses_reference_motion()
}

pub(crate) fn request_quit(app: &AppHandle) {
    QUICK_SEND.lock().unwrap().set_open(false);
    if !uses_reference_popup(&*app.state::<SharedAppState>().adapter) { app.exit(0); return; }
    let state = app.state::<QuitState>();
    let Some(token) = state.request() else { return; };
    if !POPUP_VISIBLE.load(Ordering::SeqCst) {
        complete_quit(app, token);
        return;
    }
    if let Some(popup) = app.get_webview_window("popup") {
        let _ = popup.emit(EVENT_PREPARE_QUIT, token);
    }
    // The UI owns the visual timing. A stopped/crashed renderer cannot prevent quitting forever.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(2)).await;
        complete_quit(&app, token);
    });
}

fn complete_quit(app: &AppHandle, token: u64) {
    if app.state::<QuitState>().complete(token) && !app.state::<SharedAppState>().adapter.complete_system_quit() {
        app.exit(0);
    }
}

#[tauri::command]
fn popup_animation_finished(app: AppHandle, quit_token: Option<u64>) {
    if let Some(token) = quit_token {
        complete_quit(&app, token);
        return;
    }
    if !quick_send_state().open
        && app.state::<SharedAppState>().service.get_active_popup().is_none()
    {
        if let Some(window) = app.get_webview_window("popup") { hide_popup_surface_on_ui(&app, &window, None); }
    }
}

pub(crate) fn quick_send_state() -> QuickSendState {
    *QUICK_SEND.lock().unwrap()
}

pub(crate) fn mark_quick_send_closed(revision: u64) {
    QUICK_SEND.lock().unwrap().close_if_current(revision);
}

pub(crate) fn toggle_quick_send_on_ui(app: &AppHandle) {
    let app_clone = app.clone();
    let _ = app.run_on_main_thread(move || {
        if app_clone.state::<QuitState>().token.load(Ordering::SeqCst) != 0 { return; }
        let state = app_clone.state::<SharedAppState>();
        let closed = {
            let mut quick_send = QUICK_SEND.lock().unwrap();
            if quick_send.open { Some(quick_send.set_open(false)) } else { None }
        };
        if let Some(closed) = closed {
            if let Some(win) = app_clone.get_webview_window("popup") {
                let _ = win.emit(EVENT_POPUP_QUICK_SEND, closed);
            }
            return;
        }
        if sharing_suppresses_popup(&state.service, &*state.adapter) {
            return;
        }
        if let Some(win) = app_clone.get_webview_window("popup") {
            position_popup_window(&win, &*state.adapter);
            if let Some(raw) = extract_raw_window_handle(&win) {
                state.adapter.configure_popup_window_raw(raw);
                state.adapter.set_popup_capture_excluded(raw, state.service.hide_popup_when_screen_sharing());
            }
            let _ = win.emit(EVENT_POPUP_LAYOUT, state.adapter.popup_layout());
            let opened = QUICK_SEND.lock().unwrap().set_open(true);
            show_popup_surface(&win, &*state.adapter);
            let _ = win.emit(EVENT_POPUP_QUICK_SEND, opened);
        }
    });
}

/// Coordinates focus-loss auto-hide with tray/menu-bar click toggling so clicking the
/// icon while the popover is open never hides on mouse-down and reopens on mouse-up.
#[derive(Default)]
struct PopoverTrayToggle {
    blur_hidden_at: Option<Instant>,
    hide_on_up: bool,
}

impl PopoverTrayToggle {
    const BLUR_TOGGLE_WINDOW: Duration = Duration::from_millis(250);

    fn recently_blur_hidden(&self, now: Instant) -> bool {
        self.blur_hidden_at
            .is_some_and(|at| now.saturating_duration_since(at) <= Self::BLUR_TOGGLE_WINDOW)
    }

    fn record_blur_hide(&mut self, now: Instant) {
        self.blur_hidden_at = Some(now);
    }

    fn on_left_down(&mut self, is_visible: bool, now: Instant) {
        self.hide_on_up = is_visible || self.recently_blur_hidden(now);
        self.blur_hidden_at = None;
    }

    /// Returns true if the popover should be shown, false if it should hide / stay hidden.
    fn on_left_up(&mut self, is_visible: bool, now: Instant) -> bool {
        let should_hide = is_visible || self.hide_on_up || self.recently_blur_hidden(now);
        self.hide_on_up = false;
        self.blur_hidden_at = None;
        !should_hide
    }

    fn on_explicit_show(&mut self) {
        self.blur_hidden_at = None;
        self.hide_on_up = false;
    }
}

/// Retain menu navigation until the main webview has registered its listener.
/// Acknowledging an older delivery must not clear a newer menu click.
#[derive(Default)]
struct SettingsNavigation {
    next_revision: AtomicU64,
    pending_revision: AtomicU64,
}

impl SettingsNavigation {
    fn request(&self) -> u64 {
        let revision = self.next_revision.fetch_add(1, Ordering::SeqCst) + 1;
        self.pending_revision.store(revision, Ordering::SeqCst);
        revision
    }

    fn acknowledge(&self, revision: u64) {
        let _ = self.pending_revision.compare_exchange(revision, 0, Ordering::SeqCst, Ordering::SeqCst);
    }
}

#[tauri::command]
fn get_pending_settings_request(state: State<'_, SettingsNavigation>) -> u64 {
    state.pending_revision.load(Ordering::SeqCst)
}

#[tauri::command]
fn acknowledge_settings_request(state: State<'_, SettingsNavigation>, revision: u64) {
    state.acknowledge(revision);
}

/// Subscribe before native setup mutations or the inbound MQTT bridge can emit events.
/// The receiver buffers early retained friend requests until native forwarding is ready.
fn service_with_events(
    store: Arc<dyn StateStore>, transport: Arc<dyn SyncTransport>,
) -> Result<(Arc<DearPingService>, tokio::sync::broadcast::Receiver<ServiceEvent>), String> {
    let service = Arc::new(DearPingService::new(store, transport)?);
    let events = service.subscribe();
    Ok((service, events))
}

fn command_allowed(window: &str, command: &str) -> bool {
    window == "main" || (window == "popup" && matches!(command,
        "get_app_state" | "get_system_appearance" | "get_active_popup" | "popup_layout"
        | "set_popup_input_region" | "set_popup_focusable" | "get_quick_send_open"
        | "close_quick_send" | "send_quick_ping" | "present_next_pending_popup"
        | "popup_animation_finished" | "accept_contact_request" | "acknowledge_popup"
        | "snooze_popup" | "reply_popup" | "resolve_update_notice"
    ))
}

fn refresh_autostart(state: &SharedAppState) {
    let service = state.service.clone();
    let adapter = state.adapter.clone();
    let change = state.autostart_change.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Ok(_guard) = change.try_lock() else { return; };
        if !adapter.supports_autostart() { return; }
        let enabled = adapter.is_autostart_enabled();
        if enabled != service.get_snapshot().autostart_enabled {
            if let Err(error) = service.set_autostart_flag(enabled) {
                tracing::warn!(%error, "Could not refresh the system login-item state");
            }
        }
    });
}

pub fn run(context: tauri::Context, adapter: Arc<dyn PlatformAdapter>) {
    let graceful_quit = uses_reference_popup(&*adapter);
    let app = tauri::Builder::default()
        .manage(SettingsNavigation::default())
        .manage(QuitState::default())
        .manage(Mutex::new(PopoverTrayToggle::default()))
        .plugin(tauri::plugin::Builder::<tauri::Wry, ()>::new("navigation-guard")
            .on_navigation(|_, url| allowed_app_navigation(url))
            .build())
        .setup(move |app| {
            let data_path = adapter.app_data_dir().join("state.json");
            let first_launch = !data_path.exists();
            let store = Arc::new(JsonFileStore::new(&data_path));

            let (inbound_tx, mut inbound_rx) = mpsc::unbounded_channel();
            let transport = tauri::async_runtime::block_on(async {
                Arc::new(MqttSyncTransport::spawn(inbound_tx))
            });
            let (service, mut events_rx) = service_with_events(store, transport).map_err(|error| {
                let path = data_path.display();
                let locale = adapter.system_locale().unwrap_or_default().to_ascii_lowercase();
                let message = if locale.starts_with("zh") {
                    if locale.contains("hant") || locale.contains("tw") || locale.contains("hk") {
                        format!("無法讀取或儲存本機資料。請先保留原檔，再檢查資料夾權限或從備份還原。\n{path}")
                    } else {
                        format!("无法读取或保存本机资料。请先保留原文件，再检查目录权限或从备份恢复。\n{path}")
                    }
                } else {
                    format!("DearPing could not read or save its local data. Keep the original file, then check folder access or restore a backup.\n{path}")
                };
                adapter.report_startup_error(&message);
                std::io::Error::other(error)
            })?;

            service.set_update_status(UpdateStatusInfo::idle(app.package_info().version.to_string()));

            // Apply the default once; later launches respect changes made in the app or OS.
            if first_launch && adapter.supports_autostart() {
                match commands::set_autostart_transaction(&service, &*adapter, true) {
                    Ok(_) => {}
                    Err(error) if matches!(error.as_str(), "autostart_change_failed" | "autostart_requires_approval") => {
                        tracing::warn!("Could not enable launch at startup; keeping the system setting");
                        service.set_autostart_flag(adapter.is_autostart_enabled())
                            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
                    }
                    Err(error) => return Err(std::io::Error::new(std::io::ErrorKind::Other, error).into()),
                }
            } else {
                service.set_autostart_flag(adapter.is_autostart_enabled())
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
            }

            let initial_prefs = service.get_snapshot().preferences;
            let update_events = service.clone();
            adapter.set_native_update_handler(Arc::new(move |event| {
                updates::handle_native_update_event(&update_events, event)
            }));
            let updater_service = service.clone();
            let native_updater_started = adapter.start_native_updater(
                initial_prefs.auto_download_updates,
                Arc::new(move |enabled| {
                    if updater_service.get_snapshot().preferences.auto_download_updates == enabled {
                        return enabled;
                    }
                    let patch = PreferencesPatch {
                        auto_download_updates: Some(enabled),
                        ..PreferencesPatch::default()
                    };
                    if let Err(error) = updater_service.patch_preferences(patch) {
                        tracing::warn!(%error, "Could not save native automatic update preference");
                    }
                    updater_service.get_snapshot().preferences.auto_download_updates
                }),
            );
            let shared_state = SharedAppState {
                service: service.clone(),
                adapter: adapter.clone(),
                native_updater_started,
                popover_pinned: AtomicBool::new(false),
                popover_backdrop: Mutex::new(WindowBackdrop::None),
                autostart_change: Arc::new(Mutex::new(())),
                shortcut_change: Arc::new(Mutex::new(())),
                applied_tray_prefs: Mutex::new(None),
            };
            app.manage(shared_state);

            let system_quit_app = app.handle().clone();
            adapter.set_system_quit_handler(Arc::new(move || request_quit(&system_quit_app)));

            let quick_send_app = app.handle().clone();
            adapter.set_quick_send_shortcut_handler(Arc::new(move || toggle_quick_send_on_ui(&quick_send_app)));
            if let Err(error) = commands::restore_quick_send_shortcut(&service, &*adapter) {
                tracing::warn!(%error, "Could not register initial quick-send shortcut");
            }

            let collapse_app = app.handle().clone();
            adapter.set_popup_collapse_handler(Arc::new(move || {
                let _ = collapse_app.emit(EVENT_POPUP_COLLAPSE, ());
            }));
            let pointer_app = app.handle().clone();
            adapter.set_popup_pointer_handler(Arc::new(move |x, y, inside_window| {
                if !x.is_finite() || !y.is_finite() { return; }
                if let Some(popup) = pointer_app.get_webview_window("popup") {
                    let _ = popup.emit(EVENT_POPUP_POINTER, PopupPointer { x, y, inside_window });
                }
            }));

            let click_app = app.handle().clone();
            adapter.set_popup_click_handler(Arc::new(move |x, y, inside_window| {
                if !x.is_finite() || !y.is_finite() { return; }
                if let Some(popup) = click_app.get_webview_window("popup") {
                    let _ = popup.emit(EVENT_POPUP_CLICK, PopupPointer { x, y, inside_window });
                }
            }));

            let vis_app = app.handle().clone();
            adapter.set_popover_visibility_handler(Arc::new(move |visible| {
                if let Some(main) = vis_app.get_webview_window("main") {
                    let _ = main.emit(EVENT_POPOVER_VISIBILITY, visible);
                }
                if visible { refresh_autostart(&vis_app.state::<SharedAppState>()); }
            }));

            if adapter.platform_name() == "macos" {
                if let Some(raw) = app.get_webview_window("popup").as_ref().and_then(extract_raw_window_handle) {
                    adapter.set_popup_capture_excluded(raw, initial_prefs.hide_popup_when_screen_sharing);
                }
            }
            let display_app = app.handle().clone();
            adapter.set_popup_display_change_handler(Arc::new(move || {
                sync_popup_privacy_on_ui(&display_app, true);
            }));
            sync_popup_privacy_on_ui(app.handle(), false);

            let (main_title, popup_title) = system_window_titles(adapter.system_locale().as_deref());
            if let Some(popup) = app.get_webview_window("popup") {
                let _ = popup.set_title(popup_title);
            }

            // Configure native styles for both windows via the platform adapter
            if let Some(main_win) = app.get_webview_window("main") {
                let _ = main_win.set_title(main_title);
                if let Some(raw) = extract_raw_window_handle(&main_win) {
                    adapter.configure_popover_window_raw(raw);
                }
                apply_window_theme(app.handle(), initial_prefs.theme_mode);
                let applied = apply_popover_backdrop(&main_win, &*adapter);
                if let Ok(mut slot) = app.state::<SharedAppState>().popover_backdrop.lock() {
                    *slot = applied;
                }
                position_popover_window(&main_win, &*adapter, None);

                let app_handle_for_blur = app.handle().clone();
                main_win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let state = app_handle_for_blur.state::<SharedAppState>();
                        if let Some(w) = app_handle_for_blur.get_webview_window("main") {
                            hide_main_popover(&w, &*state.adapter);
                        }
                    }
                    if let WindowEvent::Resized(_) = event {
                        // "Show desktop" / "minimize all" can minimize the popover. Without a
                        // taskbar button Windows would leave it as a caption strip on the desktop.
                        if let Some(w) = app_handle_for_blur.get_webview_window("main") {
                            if w.is_minimized().unwrap_or(false) && w.is_visible().unwrap_or(false) {
                                hide_main_popover(&w, &*app_handle_for_blur.state::<SharedAppState>().adapter);
                            }
                        }
                    }
                    if let WindowEvent::ThemeChanged(_) = event {
                        let state = app_handle_for_blur.state::<SharedAppState>();
                        if let Some(w) = app_handle_for_blur.get_webview_window("main") {
                            let applied = apply_popover_backdrop(&w, &*state.adapter);
                            if let Ok(mut slot) = state.popover_backdrop.lock() { *slot = applied; }
                        }
                    }
                    if let WindowEvent::Focused(false) = event {
                        let state = app_handle_for_blur.state::<SharedAppState>();
                        if !state.popover_pinned.load(Ordering::Relaxed)
                            && !state.adapter.is_tray_click_active()
                        {
                            if let Some(w) = app_handle_for_blur.get_webview_window("main") {
                                if is_main_popover_visible(&w, &*state.adapter) {
                                    hide_main_popover(&w, &*state.adapter);
                                    if let Ok(mut toggle) = app_handle_for_blur.state::<Mutex<PopoverTrayToggle>>().lock() {
                                        toggle.record_blur_hide(Instant::now());
                                    }
                                }
                            }
                        }
                    }
                    if let WindowEvent::Focused(true) = event {
                        refresh_autostart(&app_handle_for_blur.state::<SharedAppState>());
                    }
                });
            }

            // The macOS panel is created lazily on first use. This compositor
            // warm-up is only needed by the other platform's native surface.
            if adapter.platform_name() != "macos" {
              if let Some(popup_win) = app.get_webview_window("popup") {
                if let Some(raw) = extract_raw_window_handle(&popup_win) {
                    adapter.configure_popup_window_raw(raw);
                    adapter.set_popup_capture_excluded(
                        raw,
                        initial_prefs.hide_popup_when_screen_sharing,
                    );
                }
                position_popup_window(&popup_win, &*adapter);
                // Briefly warm up the transparent empty popup surface off-focus so WebView2 initializes
                // its GPU compositor ahead of the very first notification, then hide cleanly.
                show_popup_surface(&popup_win, &*adapter);
                let warm_presentation = POPUP_PRESENTATION.load(Ordering::SeqCst);
                let popup_warm_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(320)).await;
                    let state = popup_warm_handle.state::<SharedAppState>();
                    if state.service.get_active_popup().is_none() {
                        if let Some(w) = popup_warm_handle.get_webview_window("popup") {
                            hide_popup_surface_on_ui(&popup_warm_handle, &w, Some(warm_presentation));
                        }
                    }
                    POPUP_WARMED.store(true, Ordering::Relaxed);
                });
              }
            }

            // Build system tray / menu bar icon and context menu
            setup_tray(app.handle(), adapter.clone())?;

            // Bridge inbound sync messages into DearPingService
            let svc_inbound = service.clone();
            tauri::async_runtime::spawn(async move {
                while let Some(inbound) = inbound_rx.recv().await {
                    svc_inbound.handle_sync_inbound(inbound);
                }
            });

            // Display callbacks handle changes immediately on supported hosts.
            // Poll as a fallback and serialize privacy transitions with UI shows.
            let svc_sched = service.clone();
            let adapter_sched = adapter.clone();
            let privacy_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(Duration::from_secs(2));
                loop {
                    ticker.tick().await;
                    sync_popup_privacy_on_ui(&privacy_app, false);
                    svc_sched.tick_scheduler();
                    // Wall-clock check, so a reminder still fires after the Mac sleeps.
                    if native_updater_started {
                        updates::retry_due_update_reminder(&svc_sched, updates::now_ms(), || adapter_sched.remind_native_update());
                    }
                }
            });

            if !native_updater_started {
                // Platforms without a native updater still check GitHub shortly after startup.
                let svc_update = service.clone();
                let adapter_update = adapter.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    spawn_update_check(svc_update, adapter_update, true);
                });
            }

            // Forward service events to Tauri windows and show/hide top popup
            let app_handle_events = app.handle().clone();
            let adapter_events = adapter.clone();
            let service_events = service.clone();
            tauri::async_runtime::spawn(async move {
                let mut tray_preferences = (initial_prefs.language, initial_prefs.dnd_enabled);
                loop {
                    let batch = match events_rx.recv().await {
                        Ok(event) => [Some(event), None],
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                            tracing::warn!(skipped, "Recovering native windows from current service state");
                            recovered_service_events(service_events.get_snapshot()).map(Some)
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    };
                    for event in batch.into_iter().flatten() {
                      match event {
                        ServiceEvent::StateChanged(_) => {
                            // A burst may leave old snapshots buffered. Always publish the
                            // current committed state, including after overflow recovery.
                            let snapshot = service_events.get_snapshot();
                            let next_preferences = (snapshot.preferences.language, snapshot.preferences.dnd_enabled);
                            if uses_menu_bar_tray_menu(adapter_events.platform_name()) && next_preferences != tray_preferences {
                                tray_preferences = next_preferences;
                                let app = app_handle_events.clone();
                                let _ = app_handle_events.run_on_main_thread(move || {
                                    let state = app.state::<SharedAppState>();
                                    apply_tray_language(&app, &*state.adapter);
                                });
                            }
                            let _ = app_handle_events.emit(EVENT_STATE_CHANGED, &ClientSnapshot::redacted(snapshot));
                        }
                        ServiceEvent::PopupTriggered(payload) => {
                            show_top_popup(&app_handle_events, adapter_events.clone(), &payload);
                        }
                        ServiceEvent::PopupDismissed => {
                            reconcile_popup_dismissal_on_ui(&app_handle_events);
                        }
                      }
                    }
                }
            });

            Ok(())
        })
        .invoke_handler({
            let dispatch: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
            commands::get_app_state,
            commands::get_sync_settings,
            commands::get_system_appearance,
            commands::get_active_popup,
            commands::popup_layout,
            commands::set_popup_input_region,
            commands::set_popup_focusable,
            commands::get_quick_send_open,
            commands::close_quick_send,
            commands::trigger_quick_send,
            commands::set_shortcut_recording,
            commands::present_next_pending_popup,
            popup_animation_finished,
            get_pending_settings_request,
            acknowledge_settings_request,
            commands::create_reminder,
            commands::toggle_reminder,
            commands::update_reminder,
            commands::patch_reminder,
            commands::delete_reminder,
            commands::delete_history,
            commands::send_instant_ping,
            commands::send_quick_ping,
            commands::update_profile,
            commands::upsert_contact,
            commands::patch_contact,
            commands::delete_contact,
            commands::generate_pairing_code,
            commands::send_contact_request,
            commands::accept_contact_request,
            commands::ignore_contact_request,
            commands::reset_friend_code,
            commands::update_sync_settings,
            commands::set_autostart_enabled,
            commands::create_my_device_code,
            commands::join_my_devices,
            commands::rename_my_device,
            commands::remove_my_device,
            commands::update_preferences,
            commands::patch_preferences,
            commands::check_for_updates,
            commands::download_update,
            commands::install_update,
            commands::resolve_update_notice,
            commands::preview_popup,
            commands::acknowledge_popup,
            commands::snooze_popup,
            commands::reply_popup,
            commands::set_popover_pinned,
            commands::hide_popover,
            commands::quit_app,
            ];
            move |invoke: tauri::ipc::Invoke<tauri::Wry>| {
                if !command_allowed(invoke.message.webview_ref().label(), invoke.message.command()) {
                    invoke.resolver.reject("This command belongs to the main DearPing window");
                    return true;
                }
                dispatch(invoke)
            }
        })
        .build(context)
        .expect("error while building DearPing");
    app.run(move |app, event| {
        if graceful_quit {
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                if !app.state::<QuitState>().ready.load(Ordering::SeqCst) {
                    api.prevent_exit();
                    request_quit(app);
                }
            }
        }
    });
}

/// A bounded broadcast can drop an entire trigger/dismiss pair during a burst.
/// Recover both the data view and the actual active notification from one snapshot.
fn recovered_service_events(snapshot: AppStateSnapshot) -> [ServiceEvent; 2] {
    let popup = current_popup_presentation(&snapshot);
    [ServiceEvent::StateChanged(snapshot), popup]
}

fn current_popup_presentation(snapshot: &AppStateSnapshot) -> ServiceEvent {
    snapshot.active_popup.clone().map(ServiceEvent::PopupTriggered)
        .unwrap_or(ServiceEvent::PopupDismissed)
}

fn allowed_app_navigation(url: &tauri::Url) -> bool {
    if !url.username().is_empty() || url.password().is_some() { return false; }
    let app_origin = url.host_str() == Some("localhost") && url.scheme() == "tauri" && url.port().is_none()
        || url.host_str() == Some("tauri.localhost") && matches!(url.scheme(), "http" | "https") && url.port().is_none();
    let dev_origin = cfg!(debug_assertions) && tauri::is_dev() && url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1")) && url.port() == Some(1420);
    app_origin || dev_origin
}

#[cfg(test)]
mod navigation_tests {
    use super::{allowed_app_navigation, tray_labels, tray_in_monitor, position_on_screen, popup_delivery_is_current, AppLanguage, PopupPayload, TrayRect, WindowPosition, PhysicalPosition};

    #[test]
    fn quit_requires_its_own_completion_and_duplicate_requests_do_not_restart_it() {
        use super::{QuitState, Ordering};
        let quit = QuitState::default();
        assert!(!quit.complete(0));
        assert!(!quit.complete(1));
        assert_eq!(quit.request(), Some(1));
        assert_eq!(quit.request(), None);
        assert!(!quit.complete(0));
        assert!(!quit.complete(2));
        assert!(!quit.ready.load(Ordering::SeqCst));
        assert!(quit.complete(1));
        assert!(!quit.complete(1));
        assert!(quit.ready.load(Ordering::SeqCst));
    }

    #[test]
    fn popup_can_act_on_notifications_but_cannot_read_or_manage_credentials() {
        use super::command_allowed;
        for command in ["get_app_state", "send_quick_ping", "accept_contact_request", "reply_popup", "popup_animation_finished",
            "resolve_update_notice"] {
            assert!(command_allowed("popup", command));
        }
        for command in ["get_sync_settings", "update_sync_settings", "create_my_device_code", "install_update", "patch_reminder"] {
            assert!(!command_allowed("popup", command));
            assert!(command_allowed("main", command));
        }
    }

    #[test]
    fn quick_send_close_cannot_close_a_new_session() {
        use super::QuickSendState;
        let mut quick_send = QuickSendState { revision: 0, open: false };
        let first = quick_send.set_open(true);
        let closed = quick_send.set_open(false);
        let second = quick_send.set_open(true);
        assert!(first.revision < closed.revision && closed.revision < second.revision);

        quick_send.close_if_current(first.revision);
        assert!(quick_send.is_open_at(second.revision));
        assert!(!quick_send.is_open_at(first.revision));

        quick_send.close_if_current(second.revision);
        assert!(!quick_send.is_open_at(second.revision));
    }

    #[test]
    fn tray_click_hides_visible_or_blur_hidden_popover_without_reopening() {
        use super::{Duration, Instant, PopoverTrayToggle};
        let t0 = Instant::now();
        let mut toggle = PopoverTrayToggle::default();
        // Hidden popover -> click shows it.
        toggle.on_left_down(false, t0);
        assert!(toggle.on_left_up(false, t0 + Duration::from_millis(40)));
        // Visible popover -> blur fires right before mouse-down, then slow 800ms hold before mouse-up -> stays hidden!
        let t1 = t0 + Duration::from_secs(2);
        toggle.record_blur_hide(t1);
        toggle.on_left_down(false, t1 + Duration::from_millis(15));
        assert!(!toggle.on_left_up(false, t1 + Duration::from_millis(815)));
        // Immediate next click 80ms later -> opens cleanly with no dead cooldown!
        let t2 = t1 + Duration::from_millis(895);
        toggle.on_left_down(false, t2);
        assert!(toggle.on_left_up(false, t2 + Duration::from_millis(30)));
        // Visible popover where Focused(false) was suppressed -> Down sees visible, Up hides.
        let t3 = t2 + Duration::from_secs(1);
        toggle.on_left_down(true, t3);
        assert!(!toggle.on_left_up(true, t3 + Duration::from_millis(50)));
        // Blur hide from clicking another app 1s ago -> clicking tray opens popover normally.
        let t4 = t3 + Duration::from_secs(2);
        toggle.record_blur_hide(t4);
        let t5 = t4 + Duration::from_secs(1);
        toggle.on_left_down(false, t5);
        assert!(toggle.on_left_up(false, t5 + Duration::from_millis(30)));
    }

    #[test]
    fn startup_buffers_friend_request_and_setup_events_before_native_forwarding_starts() {
        use super::{service_with_events, now_epoch_ms, Arc, Mutex, StateStore, ServiceEvent};
        use dearping_core::domain::{PersistedState, PopupSourceKind, RelationKind};
        use dearping_core::storage::StorageError;
        use dearping_core::sync::{NoopSyncTransport, SyncInbound, WireContactRequest};
        struct MemoryStore(Mutex<PersistedState>);
        impl StateStore for MemoryStore {
            fn load(&self) -> Result<PersistedState, StorageError> { Ok(self.0.lock().unwrap().clone()) }
            fn save(&self, state: &PersistedState) -> Result<(), StorageError> { *self.0.lock().unwrap() = state.clone(); Ok(()) }
        }
        let store = Arc::new(MemoryStore(Mutex::new(PersistedState::new_default())));
        let (service, mut events) = service_with_events(store, Arc::new(NoopSyncTransport)).unwrap();
        // These can happen while the native windows/tray are still being configured.
        service.set_autostart_flag(false).unwrap();
        let metadata = serde_json::to_vec(&serde_json::json!({
            "sender_user_id": "another-user", "sender_name": "Friend", "sender_avatar_id": "boy_beanie",
            "sender_custom_avatar_url": null, "relation": RelationKind::Friend, "sent_at_ms": now_epoch_ms(),
        })).unwrap();
        let (_, sealed) = dearping_core::friend_crypto::create_request(
            &service.get_snapshot().profile.friend_code, "startup-friend-request", &metadata,
        ).unwrap();
        service.handle_sync_inbound(SyncInbound::ContactRequest {
            request_id: "startup-friend-request".into(), request: Some(WireContactRequest::Request { sealed }),
        });
        let mut saw_setup = false;
        let mut saw_request = false;
        while let Ok(event) = events.try_recv() {
            match event {
                ServiceEvent::StateChanged(state) => { saw_setup |= !state.autostart_enabled; }
                ServiceEvent::PopupTriggered(popup) => {
                    assert_eq!(popup.source_kind, PopupSourceKind::ContactRequest);
                    assert_eq!(popup.id, "startup-friend-request");
                    assert_eq!(popup.relation, Some(RelationKind::Friend));
                    assert!(popup_delivery_is_current(service.get_active_popup().as_ref(), &popup));
                    saw_request = true;
                }
                _ => {}
            }
        }
        assert!(saw_setup, "startup state events must already have a subscriber");
        assert!(saw_request, "the initial retained request must reach native forwarding");
        assert_eq!(service.get_snapshot().contact_requests.len(), 1);
    }

    #[test]
    fn monitor_translation_preserves_negative_and_offset_screen_coordinates() {
        let origin = PhysicalPosition::new(-1920, 240);
        let tray = tray_in_monitor(TrayRect {x:-1040.0, y:1240.0, width:24.0, height:24.0}, origin);
        assert_eq!((tray.x, tray.y, tray.width, tray.height), (880.0, 1000.0, 24.0, 24.0));
        let popup = position_on_screen(WindowPosition {x:700, y:0}, origin);
        assert_eq!((popup.x, popup.y), (-1220, 240));
        let above = position_on_screen(WindowPosition {x:12, y:500}, PhysicalPosition::new(200, -1440));
        assert_eq!((above.x, above.y), (212, -940));
    }

    #[test]
    fn delayed_popup_delivery_rejects_dismissed_and_replaced_messages() {
        use dearping_core::domain::PopupSourceKind;
        let expected = PopupPayload {
            id:"message".into(), occurrence_key:Some("2026-12-03 10:00".into()), source_kind:PopupSourceKind::ScheduledReminder,
            header_label:"Header".into(), message:"Message".into(), avatar_id:"girl_warm".into(), custom_avatar_url:None,
            sender_name:"Peer".into(), created_at_ms:1234, is_snooze_followup:false, origin_contact_id:Some("peer".into()),
            auto_expand:true, is_preview:false, is_default_preview:false, queued_remaining:0, is_daily_reminder:true, relation:None, reply_to_message:None,
        };
        assert!(popup_delivery_is_current(Some(&expected), &expected));
        assert!(!popup_delivery_is_current(None, &expected));
        let mut newer = expected.clone(); newer.created_at_ms += 1;
        assert!(!popup_delivery_is_current(Some(&newer), &expected));
        newer = expected.clone(); newer.occurrence_key = Some("2026-12-04 10:00".into());
        assert!(!popup_delivery_is_current(Some(&newer), &expected));
        newer = expected.clone(); newer.id = "next-message".into();
        assert!(!popup_delivery_is_current(Some(&newer), &expected));
        for kind in [PopupSourceKind::ContactRequest, PopupSourceKind::ContactAccepted] {
            let mut notice = expected.clone(); notice.source_kind = kind;
            assert!(popup_delivery_is_current(Some(&notice), &notice));
            assert!(!popup_delivery_is_current(Some(&notice), &expected));
        }
    }

    #[test]
    fn native_menu_follows_explicit_and_automatic_language() {
        assert_eq!(tray_labels(AppLanguage::En, Some("zh-CN"))[0], "Open DearPing");
        assert_eq!(tray_labels(AppLanguage::ZhTw, Some("en-GB"))[2], "結束心念");
        assert_eq!(tray_labels(AppLanguage::Auto, Some("zh-CN"))[0], "打开心念面板");
        assert_eq!(tray_labels(AppLanguage::Auto, Some("zh-Hant-HK"))[1], "預覽頂部提醒彈窗");
        assert_eq!(tray_labels(AppLanguage::Auto, Some("en-GB"))[2], "Quit DearPing");
        assert_eq!(tray_labels(AppLanguage::Auto, None)[0], "Open DearPing");
    }

    #[test]
    fn only_a_real_size_change_restores_the_popover_frame() {
        use super::popover_size_drifted;
        assert!(!popover_size_drifted((366.0, 482.0), (366.0, 482.0)));
        assert!(!popover_size_drifted((365.714, 481.714), (366.0, 482.0)), "175% rounding");
        assert!(popover_size_drifted((158.0 / 1.75, 26.0 / 1.75), (366.0, 482.0)), "minimized caption size");
        assert!(popover_size_drifted((366.0, 470.0), (366.0, 482.0)));
    }

    #[test]
    fn menu_bar_menu_only_exposes_settings_current_dnd_action_and_quit() {
        use super::tray_menu_entries;
        assert_eq!(tray_menu_entries(AppLanguage::Auto, Some("zh-CN"), "macos", false),
            [("toggle_dnd", "开启勿扰"), ("settings", "设置"), ("quit", "退出")]);
        assert_eq!(tray_menu_entries(AppLanguage::ZhCn, Some("en"), "macos", true)[0], ("toggle_dnd", "关闭勿扰"));
        assert_eq!(tray_menu_entries(AppLanguage::Auto, Some("zh-Hant-HK"), "macos", true),
            [("toggle_dnd", "關閉勿擾"), ("settings", "設定"), ("quit", "結束")]);
        assert_eq!(tray_menu_entries(AppLanguage::En, Some("zh-CN"), "macos", false)[0], ("toggle_dnd", "Turn On Do Not Disturb"));
        assert_eq!(tray_menu_entries(AppLanguage::En, None, "macos", true)[0], ("toggle_dnd", "Turn Off Do Not Disturb"));
        assert_eq!(tray_menu_entries(AppLanguage::Auto, Some("zh-CN"), "windows", true),
            [("toggle_dnd", "关闭勿扰"), ("settings", "设置"), ("quit", "退出")], "Windows matches the Mac menu");
        for dnd in [false, true] {
            assert_eq!(tray_menu_entries(AppLanguage::En, None, "linux", dnd),
                [("open", "Open DearPing"), ("preview", "Preview Notification"), ("quit", "Quit DearPing")]);
        }
    }

    #[test]
    fn settings_request_survives_initial_loading_and_old_acknowledgements() {
        use super::{SettingsNavigation, Ordering};
        let navigation = SettingsNavigation::default();
        let first = navigation.request();
        assert_eq!(navigation.pending_revision.load(Ordering::SeqCst), first);
        // Reading pending navigation is non-destructive, including StrictMode's
        // discarded initial load. Only the receiver acknowledges delivery.
        assert_eq!(navigation.pending_revision.load(Ordering::SeqCst), first);
        let second = navigation.request();
        assert!(second > first);
        navigation.acknowledge(first);
        assert_eq!(navigation.pending_revision.load(Ordering::SeqCst), second);
        navigation.acknowledge(second);
        assert_eq!(navigation.pending_revision.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn menu_dnd_toggle_preserves_other_preferences_and_publishes_saved_state() {
        use super::{toggle_tray_dnd, service_with_events, Arc, Mutex, StateStore, ServiceEvent};
        use dearping_core::domain::{AppPreferences, PersistedState};
        use dearping_core::storage::StorageError;
        use dearping_core::sync::NoopSyncTransport;
        struct Store(Mutex<PersistedState>);
        impl StateStore for Store {
            fn load(&self) -> Result<PersistedState, StorageError> { Ok(self.0.lock().unwrap().clone()) }
            fn save(&self, state: &PersistedState) -> Result<(), StorageError> { *self.0.lock().unwrap() = state.clone(); Ok(()) }
        }
        let mut persisted = PersistedState::new_default();
        persisted.preferences = AppPreferences { theme_mode: super::ThemeMode::Dark,
            language: AppLanguage::ZhTw, dnd_enabled: false, auto_expand_popup: false,
            hide_popup_when_screen_sharing: false, auto_download_updates: false,
            ..AppPreferences::default() };
        let store = Arc::new(Store(Mutex::new(persisted)));
        let (service, mut events) = service_with_events(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
        let original = service.get_snapshot().preferences;
        for enabled in [true, false] {
            toggle_tray_dnd(&service).unwrap();
            let saved = store.0.lock().unwrap().preferences.clone();
            assert_eq!(saved.dnd_enabled, enabled);
            let mut expected = original.clone(); expected.dnd_enabled = enabled;
            assert_eq!(serde_json::to_value(saved).unwrap(), serde_json::to_value(expected).unwrap());
            match events.try_recv().unwrap() {
                ServiceEvent::StateChanged(state) => assert_eq!(state.preferences.dnd_enabled, enabled),
                _ => panic!("DND toggle must publish the committed state"),
            }
        }
    }

    #[test]
    fn broadcast_overflow_recovers_final_active_popup_and_dismissal() {
        use super::{recovered_service_events, service_with_events, Arc, Mutex, StateStore, ServiceEvent};
        use dearping_core::domain::{PersistedState, PreferencesPatch};
        use dearping_core::storage::StorageError;
        use dearping_core::sync::NoopSyncTransport;
        struct Store(Mutex<PersistedState>);
        impl StateStore for Store {
            fn load(&self) -> Result<PersistedState, StorageError> { Ok(self.0.lock().unwrap().clone()) }
            fn save(&self, state: &PersistedState) -> Result<(), StorageError> { *self.0.lock().unwrap() = state.clone(); Ok(()) }
        }
        let (service, mut events) = service_with_events(Arc::new(Store(Mutex::new(PersistedState::new_default()))), Arc::new(NoopSyncTransport)).unwrap();
        for i in 0..256 {
            service.patch_preferences(PreferencesPatch { dnd_enabled:Some(i%2==0), ..Default::default() }).unwrap();
        }
        let popup = service.trigger_preview_popup(None);
        assert!(matches!(events.try_recv(), Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_))));
        let [state, notification] = recovered_service_events(service.get_snapshot());
        assert!(matches!(state, ServiceEvent::StateChanged(s) if !s.preferences.dnd_enabled));
        assert!(matches!(notification, ServiceEvent::PopupTriggered(p) if p.id == popup.id && p.created_at_ms == popup.created_at_ms));
        service.clear_active_popup();
        let [_, notification] = recovered_service_events(service.get_snapshot());
        assert!(matches!(notification, ServiceEvent::PopupDismissed));
    }

    #[test]
    fn a_late_dismissal_cannot_replace_the_new_active_popup_with_an_empty_view() {
        use super::{current_popup_presentation, ServiceEvent};
        use super::{Arc, Mutex, StateStore};
        use dearping_core::domain::PersistedState;
        use dearping_core::storage::StorageError;
        struct Store(Mutex<PersistedState>);
        impl StateStore for Store {
            fn load(&self)->Result<PersistedState,StorageError>{Ok(self.0.lock().unwrap().clone())}
            fn save(&self,s:&PersistedState)->Result<(),StorageError>{*self.0.lock().unwrap()=s.clone();Ok(())}
        }
        let service=dearping_core::service::DearPingService::new(Arc::new(Store(Mutex::new(PersistedState::new_default()))),Arc::new(dearping_core::sync::NoopSyncTransport)).unwrap();
        use dearping_core::domain::SendInstantPingInput;
        service.send_instant_ping(SendInstantPingInput{content:"A".into(),target_contact_id:"self".into(),..Default::default()}).unwrap();
        let old=service.get_active_popup().unwrap();
        service.acknowledge_popup().unwrap();
        service.send_instant_ping(SendInstantPingInput{content:"B".into(),target_contact_id:"self".into(),..Default::default()}).unwrap();
        let new=service.get_active_popup().unwrap();
        assert_ne!(old.id,new.id);
        // A delayed Dismissed(old) reaches the main-thread presentation decision
        // only after Triggered(new); the current service state wins.
        assert!(matches!(current_popup_presentation(&service.get_snapshot()), ServiceEvent::PopupTriggered(p) if p.id==new.id && p.created_at_ms==new.created_at_ms));
        service.clear_active_popup();
        assert!(matches!(current_popup_presentation(&service.get_snapshot()), ServiceEvent::PopupDismissed));
    }

    #[test]
    fn embedded_windows_never_navigate_to_remote_or_credentialed_pages() {
        for raw in ["tauri://localhost/index.html#popup", "http://tauri.localhost/index.html", "https://tauri.localhost/"] {
            assert!(allowed_app_navigation(&raw.parse().unwrap()), "{raw}");
        }
        for raw in ["https://github.com/NCFXZ/DearPing", "https://evil.test/", "tauri://localhost.evil/", "http://tauri.localhost.evil/", "http://user@tauri.localhost/", "https://tauri.localhost:8443/", "file:///C:/Windows/test.html", "data:text/html,hello"] {
            assert!(!allowed_app_navigation(&raw.parse().unwrap()), "{raw}");
        }
        assert_eq!(allowed_app_navigation(&"http://127.0.0.1:1420/".parse().unwrap()), cfg!(debug_assertions) && tauri::is_dev());
        assert!(!allowed_app_navigation(&"http://127.0.0.1:1430/".parse().unwrap()));
        for raw in ["javascript:alert(1)", "data:text/html,<script>0</script>", "about:blank", "https://tauri.localhost./", "https://tauri.localhost@evil.test/", "http://evil.test@127.0.0.1:1420/", "tauri://localhost:1420/", "https://localhost:1420/", "http://127.0.0.1:1421/", "https://tauri.localhost:8443/", "http://[::1]:1420/"] {
            assert!(!allowed_app_navigation(&raw.parse().unwrap()), "origin confusion accepted: {raw}");
        }
    }
}

fn setup_tray(app: &AppHandle, adapter: Arc<dyn PlatformAdapter>) -> tauri::Result<()> {
    let preferences = app.state::<SharedAppState>().service.get_snapshot().preferences;
    let locale = adapter.system_locale();
    let menu = build_tray_menu(app, preferences.language, locale.as_deref(),
        adapter.platform_name(), preferences.dnd_enabled)?;

    let mut builder = TrayIconBuilder::with_id("dearping-tray")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip(system_window_titles(locale.as_deref()).0);

    if let Some(artwork) = adapter.tray_artwork(preferences.dnd_enabled) {
        builder = builder.icon(tauri::image::Image::new_owned(artwork.rgba, artwork.width, artwork.height));
    } else if let Some(png) = adapter.tray_icon_png() {
        builder = builder.icon_templated(tauri::image::Image::from_bytes(png)?);
    } else if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    let adapter_for_click = adapter.clone();
    let tray = builder
        .on_menu_event(|app, event| match event.id.as_ref() {
            "settings" => {
                let state = app.state::<SharedAppState>();
                if !uses_menu_bar_tray_menu(state.adapter.platform_name()) { return; }
                let revision = app.state::<SettingsNavigation>().request();
                if let Some(win) = app.get_webview_window("main") {
                    if let Ok(mut toggle) = app.state::<Mutex<PopoverTrayToggle>>().lock() {
                        toggle.on_explicit_show();
                    }
                    show_main_popover(&win, &*state.adapter, None);
                    let _ = win.emit(EVENT_OPEN_SETTINGS, revision);
                }
            }
            "toggle_dnd" => {
                let state = app.state::<SharedAppState>();
                if !uses_menu_bar_tray_menu(state.adapter.platform_name()) { return; }
                if let Err(error) = toggle_tray_dnd(&state.service) {
                    tracing::warn!(%error, "Could not change Do Not Disturb from the menu bar");
                }
            }
            "open" => {
                if let Some(win) = app.get_webview_window("main") {
                    if let Ok(mut toggle) = app.state::<Mutex<PopoverTrayToggle>>().lock() {
                        toggle.on_explicit_show();
                    }
                    let state = app.state::<SharedAppState>();
                    show_main_popover(&win, &*state.adapter, None);
                }
            }
            "preview" => {
                let state = app.state::<SharedAppState>();
                state.service.trigger_preview_popup(None);
            }
            "quit" => {
                request_quit(app);
            }
            _ => {}
        })
        .on_tray_icon_event(move |tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state,
                rect,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    let visible = is_main_popover_visible(&win, &*adapter_for_click);
                    let now = Instant::now();
                    match button_state {
                        MouseButtonState::Down => {
                            if let Ok(mut toggle) = app.state::<Mutex<PopoverTrayToggle>>().lock() {
                                toggle.on_left_down(visible, now);
                            }
                        }
                        MouseButtonState::Up => {
                            let should_show = app
                                .state::<Mutex<PopoverTrayToggle>>()
                                .lock()
                                .map(|mut toggle| toggle.on_left_up(visible, now))
                                .unwrap_or(!visible);
                            if !should_show {
                                if visible {
                                    hide_main_popover(&win, &*adapter_for_click);
                                }
                            } else {
                                let (rx, ry) = match rect.position {
                                    tauri::Position::Physical(p) => (p.x as f64, p.y as f64),
                                    tauri::Position::Logical(p) => (p.x, p.y),
                                };
                                let (rw, rh) = match rect.size {
                                    tauri::Size::Physical(s) => (s.width as f64, s.height as f64),
                                    tauri::Size::Logical(s) => (s.width, s.height),
                                };
                                let tray_rect = TrayRect {
                                    x: rx,
                                    y: ry,
                                    width: rw,
                                    height: rh,
                                };
                                show_main_popover(&win, &*adapter_for_click, Some(tray_rect));
                            }
                        }
                    }
                }
            }
        })
        .build(app)?;

    #[cfg(target_os = "macos")]
    {
        let anchor_adapter = adapter.clone();
        tray.with_inner_tray_icon(move |inner| {
            if let Some(item) = inner.ns_status_item() {
                anchor_adapter.configure_tray_icon_raw(&*item as *const _ as usize);
            }
        })?;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = tray;
    let artwork_app = app.clone();
    adapter.set_tray_artwork_change_handler(Arc::new(move || {
        let app = artwork_app.clone();
        let _ = artwork_app.run_on_main_thread(move || refresh_tray_artwork(&app));
    }));
    adapter.set_tray_dnd(preferences.dnd_enabled);
    if let Ok(mut applied) = app.state::<SharedAppState>().applied_tray_prefs.lock() {
        *applied = Some((preferences.language, preferences.dnd_enabled));
    }
    if let Some(win) = app.get_webview_window("main") {
        position_popover_window(&win, &*adapter, None);
    }
    Ok(())
}

fn resolved_tray_language(language: AppLanguage, locale: Option<&str>) -> AppLanguage {
    let locale = locale.unwrap_or("en").to_ascii_lowercase();
    if language != AppLanguage::Auto { language }
        else if locale.starts_with("zh-tw") || locale.starts_with("zh-hk") || locale.starts_with("zh-mo") || locale.starts_with("zh-hant") { AppLanguage::ZhTw }
        else if locale.starts_with("zh") { AppLanguage::ZhCn } else { AppLanguage::En }
}

fn system_window_titles(locale: Option<&str>) -> (&'static str, &'static str) {
    match resolved_tray_language(AppLanguage::Auto, locale) {
        AppLanguage::ZhCn | AppLanguage::ZhTw => ("心念", "心念通知"),
        _ => ("DearPing", "DearPing Notification"),
    }
}

#[test]
fn system_window_titles_follow_simplified_traditional_and_english_fallback() {
    for locale in ["zh-CN", "zh-SG", "zh-Hans", "zh-TW", "zh-HK", "zh-MO", "zh-Hant"] {
        assert_eq!(system_window_titles(Some(locale)), ("心念", "心念通知"));
    }
    for locale in [Some("en-GB"), Some("fr-FR"), Some("ja-JP"), None] {
        assert_eq!(system_window_titles(locale), ("DearPing", "DearPing Notification"));
    }
}

fn tray_labels(language: AppLanguage, locale: Option<&str>) -> [&'static str; 3] {
    match resolved_tray_language(language, locale) {
        AppLanguage::ZhCn => ["打开心念面板", "预览顶部提醒弹窗", "退出心念"],
        AppLanguage::ZhTw => ["打開心念面板", "預覽頂部提醒彈窗", "結束心念"],
        _ => ["Open DearPing", "Preview Notification", "Quit DearPing"],
    }
}

/// macOS and Windows share the menu-bar menu: current do-not-disturb action, settings, quit.
/// Other hosts keep the original open / preview / quit menu.
fn uses_menu_bar_tray_menu(platform: &str) -> bool {
    matches!(platform, "macos" | "windows")
}

fn tray_menu_entries(language: AppLanguage, locale: Option<&str>, platform: &str, dnd: bool) -> [(&'static str, &'static str); 3] {
    if uses_menu_bar_tray_menu(platform) {
        let labels = match resolved_tray_language(language, locale) {
            AppLanguage::ZhCn => ["设置", if dnd { "关闭勿扰" } else { "开启勿扰" }, "退出"],
            AppLanguage::ZhTw => ["設定", if dnd { "關閉勿擾" } else { "開啟勿擾" }, "結束"],
            _ => ["Settings", if dnd { "Turn Off Do Not Disturb" } else { "Turn On Do Not Disturb" }, "Quit"],
        };
        [("toggle_dnd", labels[1]), ("settings", labels[0]), ("quit", labels[2])]
    } else {
        let labels = tray_labels(language, locale);
        [("open", labels[0]), ("preview", labels[1]), ("quit", labels[2])]
    }
}

fn toggle_tray_dnd(service: &DearPingService) -> Result<(), String> {
    let enabled = service.get_snapshot().preferences.dnd_enabled;
    service.patch_preferences(PreferencesPatch { dnd_enabled: Some(!enabled), ..PreferencesPatch::default() })?;
    Ok(())
}

fn build_tray_menu(app: &AppHandle, language: AppLanguage, locale: Option<&str>, platform: &str, dnd: bool) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let entries = tray_menu_entries(language, locale, platform, dnd);
    let first = MenuItemBuilder::with_id(entries[0].0, entries[0].1).build(app)?;
    let second = MenuItemBuilder::with_id(entries[1].0, entries[1].1).build(app)?;
    let quit = MenuItemBuilder::with_id(entries[2].0, entries[2].1).build(app)?;
    if uses_menu_bar_tray_menu(platform) {
        MenuBuilder::new(app).items(&[&first, &second]).separator().item(&quit).build()
    } else {
        MenuBuilder::new(app).items(&[&first, &second, &quit]).build()
    }
}

pub(crate) fn apply_tray_language(app: &AppHandle, adapter: &dyn PlatformAdapter) {
    let Some(tray) = app.tray_by_id("dearping-tray") else { return; };
    let state = app.state::<SharedAppState>();
    let prefs = state.service.get_snapshot().preferences;
    let next = (prefs.language, prefs.dnd_enabled);
    if let Ok(applied) = state.applied_tray_prefs.lock() {
        if *applied == Some(next) {
            return;
        }
    }
    adapter.set_tray_dnd(prefs.dnd_enabled);
    refresh_tray_artwork(app);
    match build_tray_menu(
        app,
        prefs.language,
        adapter.system_locale().as_deref(),
        adapter.platform_name(),
        prefs.dnd_enabled,
    ) {
        Ok(menu) => {
            if tray.set_menu(Some(menu)).is_ok() {
                if let Ok(mut applied) = state.applied_tray_prefs.lock() {
                    *applied = Some(next);
                }
            }
        }
        Err(error) => tracing::warn!(%error, "Could not update tray language"),
    }
}

/// Redraws host-drawn tray artwork for the saved do-not-disturb state. UI thread only.
fn refresh_tray_artwork(app: &AppHandle) {
    let Some(tray) = app.tray_by_id("dearping-tray") else { return; };
    let state = app.state::<SharedAppState>();
    let dnd = state.service.get_snapshot().preferences.dnd_enabled;
    if let Some(artwork) = state.adapter.tray_artwork(dnd) {
        if let Err(error) = tray.set_icon(Some(tauri::image::Image::new_owned(artwork.rgba, artwork.width, artwork.height))) {
            tracing::warn!(%error, "Could not update the tray icon");
        }
    }
}

/// Applies the platform's native material (Acrylic / vibrancy) behind the transparent popover
/// webview. Skipped when the user asked the OS to reduce transparency.
fn apply_popover_backdrop(win: &WebviewWindow, adapter: &dyn PlatformAdapter) -> WindowBackdrop {
    let appearance = adapter.system_appearance();
    if adapter.platform_name() == "macos" {
        // The adapter masks its own material to the visible card. A Tauri window
        // effect would also blur the transparent 26pt shadow margin.
        if let Some(raw) = extract_raw_window_handle(win) {
            adapter.configure_popover_window_raw(raw);
        }
        return if appearance.reduce_transparency { WindowBackdrop::None } else { appearance.window_backdrop };
    }
    if appearance.reduce_transparency || appearance.window_backdrop == WindowBackdrop::None {
        let _ = win.set_effects(None::<tauri::utils::config::WindowEffectsConfig>);
        return WindowBackdrop::None;
    }
    let effect = match appearance.window_backdrop {
        WindowBackdrop::Acrylic => Effect::Acrylic,
        WindowBackdrop::Vibrancy => Effect::Popover,
        WindowBackdrop::None => return WindowBackdrop::None,
    };
    let effects = EffectsBuilder::new()
        .effect(effect)
        .state(EffectState::Active)
        .radius(22.0)
        .build();
    match win.set_effects(effects) {
        Ok(()) => appearance.window_backdrop,
        Err(err) => {
            tracing::warn!("failed to apply popover window material: {err}");
            WindowBackdrop::None
        }
    }
}

pub(crate) fn apply_window_theme(app: &AppHandle, mode: ThemeMode) {
    let target = match mode {
        ThemeMode::System => None,
        ThemeMode::Light => Some(tauri::Theme::Light),
        ThemeMode::Dark => Some(tauri::Theme::Dark),
    };
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_theme(target);
    }
}

pub(crate) fn apply_popup_capture_exclusion(app: &AppHandle) {
    let app_clone = app.clone();
    let _ = app.run_on_main_thread(move || {
        let state = app_clone.state::<SharedAppState>();
        let excluded = state.service.hide_popup_when_screen_sharing();
        if let Some(win) = app_clone.get_webview_window("popup") {
            if let Some(raw) = extract_raw_window_handle(&win) {
                state.adapter.set_popup_capture_excluded(raw, excluded);
            }
        }
        sync_popup_privacy_on_ui(&app_clone, false);
    });
}

fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn spawn_update_check(
    service: Arc<DearPingService>,
    adapter: Arc<dyn PlatformAdapter>,
    allow_auto_download: bool,
) {
    let Some(operation) = UpdateOperation::begin() else { return; };

    let prev = service.get_update_status();
    let current_version = prev.current_version.clone();
    service.set_update_status(UpdateStatusInfo {
        state: UpdateState::Checking,
        error: None,
        ..prev
    });

    tauri::async_runtime::spawn(async move {
        let _operation = operation;
        let check_res =
            check_github_latest_release(&current_version, adapter.platform_name()).await;
        let checked_at = now_epoch_ms();

        let should_download = match check_res {
            Ok(mut info) if info.has_update => {
                if !adapter.supports_in_app_updates() {
                    info.asset_name = None;
                    info.asset_download_url = None;
                    info.asset_size = None;
                }
                let auto_dl = allow_auto_download
                    && service.get_snapshot().preferences.auto_download_updates
                    && info.asset_download_url.is_some();
                service.set_update_status(UpdateStatusInfo {
                    state: UpdateState::Available,
                    current_version: current_version.clone(),
                    latest_version: Some(info.latest_version),
                    release_notes: info.release_notes,
                    release_url: Some(info.release_url),
                    asset_name: info.asset_name,
                    asset_download_url: info.asset_download_url,
                    downloaded_path: None,
                    downloaded_bytes: 0,
                    total_bytes: info.asset_size,
                    last_checked_ms: Some(checked_at),
                    error: None,
                });
                auto_dl
            }
            Ok(info) => {
                service.set_update_status(UpdateStatusInfo {
                    state: UpdateState::UpToDate,
                    current_version: current_version.clone(),
                    latest_version: Some(info.latest_version),
                    release_notes: None,
                    release_url: Some(info.release_url),
                    asset_name: None,
                    asset_download_url: None,
                    downloaded_path: None,
                    downloaded_bytes: 0,
                    total_bytes: None,
                    last_checked_ms: Some(checked_at),
                    error: None,
                });
                false
            }
            Err(err) => {
                let cur = service.get_update_status();
                service.set_update_status(UpdateStatusInfo {
                    state: UpdateState::Error,
                    last_checked_ms: Some(checked_at),
                    error: Some(err),
                    ..cur
                });
                false
            }
        };

        if should_download {
            run_update_download_inner(service, adapter).await;
        }
    });
}

pub(crate) fn spawn_update_download(
    service: Arc<DearPingService>,
    adapter: Arc<dyn PlatformAdapter>,
) {
    let Some(operation) = UpdateOperation::begin() else { return; };

    tauri::async_runtime::spawn(async move {
        let _operation = operation;
        run_update_download_inner(service, adapter).await;
    });
}

async fn run_update_download_inner(
    service: Arc<DearPingService>,
    adapter: Arc<dyn PlatformAdapter>,
) {
    let status = service.get_update_status();
    let (Some(url), Some(asset_name)) = (
        status.asset_download_url.clone(),
        status.asset_name.clone(),
    ) else {
        return;
    };

    let dest_dir = adapter.app_data_dir().join("updates");
    let current_ver = status.current_version.clone();
    *VERIFIED_UPDATE.lock().unwrap() = None;
    service.set_update_status(UpdateStatusInfo {
        state: UpdateState::Downloading,
        downloaded_bytes: 0,
        error: None,
        ..status.clone()
    });

    let svc_for_prog = service.clone();
    let base_status = status.clone();
    let download_res = download_verified_release_asset(
        &url,
        &dest_dir,
        &asset_name,
        &current_ver,
        move |downloaded, total| {
            svc_for_prog.set_update_status(UpdateStatusInfo {
                state: UpdateState::Downloading,
                downloaded_bytes: downloaded,
                total_bytes: total.or(base_status.total_bytes),
                error: None,
                ..base_status.clone()
            });
        },
    )
    .await;

    match download_res {
        Ok(update) => {
            let path = update.path().to_string_lossy().into_owned();
            *VERIFIED_UPDATE.lock().unwrap() = Some(update);
            let cur = service.get_update_status();
            service.set_update_status(UpdateStatusInfo {
                state: UpdateState::ReadyToInstall,
                downloaded_path: Some(path),
                error: None,
                ..cur
            });
        }
        Err(err) => {
            let cur = service.get_update_status();
            service.set_update_status(UpdateStatusInfo {
                state: UpdateState::Error,
                error: Some(err),
                ..cur
            });
        }
    }
}

/// Serialize the active-state check and UI delivery with all popup shows. An
/// acknowledgement may publish its old dismissal after another thread creates B.
fn reconcile_popup_dismissal_on_ui(app: &AppHandle) {
    let app_clone = app.clone();
    let _ = app.run_on_main_thread(move || {
        let state = app_clone.state::<SharedAppState>();
        if let Some(current) = state.service.get_active_popup() {
            show_top_popup_on_ui(&app_clone, &*state.adapter, &current);
            return;
        }
        let _ = app_clone.emit(EVENT_POPUP_DISMISSED, ());
        let app_for_hide = app_clone.clone();
        let presentation = POPUP_PRESENTATION.load(Ordering::SeqCst);
        // Reference notifications report their own completed departure; this is only a fallback.
        let delay = if uses_reference_popup(&*state.adapter) { Duration::from_secs(2) } else { Duration::from_millis(440) };
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(delay).await;
            let state = app_for_hide.state::<SharedAppState>();
            if !quick_send_state().open && state.service.get_active_popup().is_none() {
                if let Some(window) = app_for_hide.get_webview_window("popup") {
                    hide_popup_surface_on_ui(&app_for_hide, &window, Some(presentation));
                }
            }
        });
    });
}

fn sharing_suppresses_popup(service: &DearPingService, adapter: &dyn PlatformAdapter) -> bool {
    adapter.popup_privacy_state().suppresses_popup(service.hide_popup_when_screen_sharing())
}

fn sync_popup_privacy_on_ui(app: &AppHandle, display_changed: bool) {
    let current = app.clone();
    let _ = app.run_on_main_thread(move || {
        if current.state::<QuitState>().token.load(Ordering::SeqCst) != 0 { return; }
        let state = current.state::<SharedAppState>();
        let suppressed = sharing_suppresses_popup(&state.service, &*state.adapter);
        state.service.set_runtime_suppressed(suppressed);
        if state.service.get_active_popup().is_none() && !quick_send_state().open { return; }
        if suppressed {
            defer_popup_for_sharing(&current, &state.service);
        } else if display_changed && POPUP_VISIBLE.load(Ordering::SeqCst) {
            if let Some(win) = current.get_webview_window("popup") {
                position_popup_window(&win, &*state.adapter);
                let _ = win.emit(EVENT_POPUP_LAYOUT, state.adapter.popup_layout());
                show_popup_surface(&win, &*state.adapter);
            }
        }
    });
}

/// Keep the notification unread and queued; privacy changes hide immediately, without a close animation.
fn defer_popup_for_sharing(app: &AppHandle, service: &DearPingService) {
    let closed = QUICK_SEND.lock().unwrap().set_open(false);
    let _ = app.emit(EVENT_POPUP_QUICK_SEND, closed);
    service.requeue_active_popup();
    let _ = app.emit(EVENT_POPUP_DISMISSED, ());
    if let Some(win) = app.get_webview_window("popup") {
        hide_popup_surface_on_ui(app, &win, None);
    }
}

fn show_top_popup(
    app: &AppHandle,
    adapter: Arc<dyn PlatformAdapter>,
    payload: &PopupPayload,
) {
    let app_clone = app.clone();
    let payload = payload.clone();
    let _ = app.run_on_main_thread(move || {
        show_top_popup_on_ui(&app_clone, &*adapter, &payload);
    });
}

fn show_popup_surface(win: &WebviewWindow, adapter: &dyn PlatformAdapter) {
    POPUP_PRESENTATION.fetch_add(1, Ordering::SeqCst);
    POPUP_VISIBLE.store(true, Ordering::SeqCst);
    if extract_raw_window_handle(win).is_some_and(|raw| adapter.show_popup_window_raw(raw)) { return; }
    let _ = win.show();
}

fn hide_popup_surface_on_ui(app: &AppHandle, win: &WebviewWindow, presentation: Option<u64>) {
    let win = win.clone();
    let app_clone = app.clone();
    let _ = app.run_on_main_thread(move || {
        // An earlier timeout must not cut short a later popup's departure even
        // when the service has already cleared that later popup from its queue.
        if presentation.is_some_and(|expected| expected != POPUP_PRESENTATION.load(Ordering::SeqCst)) {
            return;
        }
        let state = app_clone.state::<SharedAppState>();
        // A newer popup or an interactive Quick-Send panel can own the surface while this hide is queued.
        if (state.service.get_active_popup().is_some() || quick_send_state().open)
            && !sharing_suppresses_popup(&state.service, &*state.adapter) { return; }
        POPUP_VISIBLE.store(false, Ordering::SeqCst);
        state.adapter.set_popup_focusable(false);
        if extract_raw_window_handle(&win).is_some_and(|raw| state.adapter.hide_popup_window_raw(raw)) { return; }
        let _ = win.hide();
    });
}

fn show_top_popup_on_ui(
    app: &AppHandle,
    adapter: &dyn PlatformAdapter,
    payload: &PopupPayload,
) {
    let state = app.state::<SharedAppState>();
    if app.state::<QuitState>().token.load(Ordering::SeqCst) != 0 { return; }
    let active = state.service.get_active_popup();
    if !popup_delivery_is_current(active.as_ref(), payload) { return; }
    if sharing_suppresses_popup(&state.service, adapter) {
        state.service.set_runtime_suppressed(true);
        defer_popup_for_sharing(app, &state.service);
        return;
    }
    if let Some(win) = app.get_webview_window("popup") {
        position_popup_window(&win, adapter);
        if let Some(raw) = extract_raw_window_handle(&win) {
            adapter.configure_popup_window_raw(raw);
            adapter.set_popup_capture_excluded(raw, state.service.hide_popup_when_screen_sharing());
        }
        let _ = win.emit(EVENT_POPUP_LAYOUT, adapter.popup_layout());
        let was_visible = win.is_visible().unwrap_or(false);
        show_popup_surface(&win, adapter);

        // Give Windows DWM + WebView2 compositor 1–2 frames to wake up before starting frame 0
        // of the Dynamic Island spring animation so there is zero cold-start stutter.
        let delay_ms = if adapter.platform_name() == "macos" || was_visible {
            0
        } else if POPUP_WARMED.load(Ordering::Relaxed) {
            24
        } else {
            95
        };

        let win_clone = win.clone();
        let payload_clone = payload.clone();
        tauri::async_runtime::spawn(async move {
            if delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
            let active = win_clone.state::<SharedAppState>().service.get_active_popup();
            let state = win_clone.state::<SharedAppState>();
            if !sharing_suppresses_popup(&state.service, &*state.adapter) && popup_delivery_is_current(active.as_ref(), &payload_clone) {
                let _ = win_clone.emit(EVENT_POPUP_TRIGGERED, active.unwrap());
            }
        });
    }
}

pub(crate) fn is_main_popover_visible(win: &WebviewWindow, adapter: &dyn PlatformAdapter) -> bool {
    if let Some(visible) = extract_raw_window_handle(win).and_then(|raw| adapter.is_popover_visible_raw(raw)) {
        return visible;
    }
    // A minimized popover is not on screen: the next tray click must bring it back, not hide it.
    win.is_visible().unwrap_or(false) && !win.is_minimized().unwrap_or(false)
}

pub(crate) fn show_main_popover(
    win: &WebviewWindow,
    adapter: &dyn PlatformAdapter,
    tray_rect: Option<TrayRect>,
) {
    position_popover_window(win, adapter, tray_rect);
    if extract_raw_window_handle(win).is_some_and(|raw| adapter.show_popover_window_raw(raw)) {
        return;
    }
    let _ = win.show();
    let _ = win.set_focus();
    let _ = win.emit(EVENT_POPOVER_VISIBILITY, true);
}

pub(crate) fn hide_main_popover(win: &WebviewWindow, adapter: &dyn PlatformAdapter) {
    if extract_raw_window_handle(win).is_some_and(|raw| adapter.hide_popover_window_raw(raw)) {
        return;
    }
    let _ = win.hide();
    let _ = win.emit(EVENT_POPOVER_VISIBILITY, false);
}

fn position_popover_window(
    win: &WebviewWindow,
    adapter: &dyn PlatformAdapter,
    tray_rect: Option<TrayRect>,
) {
    if extract_raw_window_handle(win).is_some_and(|raw| adapter.position_popover_window_raw(raw, tray_rect)) { return; }
    restore_popover_frame(win);
    let monitor = tray_rect.and_then(|rect| win.monitor_from_point(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0).ok().flatten())
        .or_else(|| win.current_monitor().ok().flatten())
        .or_else(|| win.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };
    let origin = *monitor.position();
    let tray_rect = tray_rect.map(|rect| tray_in_monitor(rect, origin));
    let mon_size = monitor.size();
    let scale = monitor.scale_factor();
    let win_size = win
        .outer_size()
        .unwrap_or(tauri::PhysicalSize::new(384, 510));
    let pos = adapter.compute_popover_position(
        tray_rect,
        mon_size.width,
        mon_size.height,
        scale,
        win_size.width,
        win_size.height,
    );
    let _ = win.set_position(position_on_screen(pos, origin));
}

/// The popover has a fixed configured size. If the system minimized it (e.g. "minimize all")
/// and it was hidden meanwhile, Windows can bring it back at the 158×26 size of a minimized
/// caption; restore the configured size before it is positioned and shown.
fn restore_popover_frame(win: &WebviewWindow) {
    if win.is_minimized().unwrap_or(false) {
        // Hiding first keeps the following show a plain show wherever the runtime can leave
        // the minimized state without restoring it.
        let _ = win.hide();
    }
    // Restores whatever is still minimized. Once the platform adapter has left the minimize,
    // this only clears the runtime's cached minimized state, which would otherwise skip focusing.
    let _ = win.unminimize();
    let config = win.app_handle().config();
    let Some(window) = config.app.windows.iter().find(|window| window.label == win.label()) else { return; };
    let (Ok(size), Ok(scale)) = (win.inner_size(), win.scale_factor()) else { return; };
    let size = size.to_logical::<f64>(scale);
    if popover_size_drifted((size.width, size.height), (window.width, window.height)) {
        let _ = win.set_size(tauri::LogicalSize::new(window.width, window.height));
    }
}

/// Physical-pixel rounding at fractional scales moves the logical size by under one point.
fn popover_size_drifted(current: (f64, f64), configured: (f64, f64)) -> bool {
    (current.0 - configured.0).abs() > 1.0 || (current.1 - configured.1).abs() > 1.0
}

fn position_popup_window(win: &WebviewWindow, adapter: &dyn PlatformAdapter) {
    if extract_raw_window_handle(win).is_some_and(|raw| adapter.position_popup_window_raw(raw)) { return; }
    let Ok(Some(monitor)) = win.primary_monitor() else {
        return;
    };
    let mon_size = monitor.size();
    let scale = monitor.scale_factor();
    let win_size = win
        .outer_size()
        .unwrap_or(tauri::PhysicalSize::new(430, 160));
    let pos = adapter.compute_popup_position(mon_size.width, scale, win_size.width);
    let _ = win.set_position(position_on_screen(pos, *monitor.position()));
}

fn tray_in_monitor(rect: TrayRect, origin: PhysicalPosition<i32>) -> TrayRect {
    TrayRect { x: rect.x - f64::from(origin.x), y: rect.y - f64::from(origin.y), ..rect }
}

fn position_on_screen(position: WindowPosition, origin: PhysicalPosition<i32>) -> PhysicalPosition<i32> {
    PhysicalPosition::new(origin.x.saturating_add(position.x), origin.y.saturating_add(position.y))
}

fn popup_delivery_is_current(active: Option<&PopupPayload>, expected: &PopupPayload) -> bool {
    active.is_some_and(|current| current.id == expected.id && current.occurrence_key == expected.occurrence_key &&
        current.source_kind == expected.source_kind && current.created_at_ms == expected.created_at_ms && current.is_preview == expected.is_preview)
}

fn extract_raw_window_handle(win: &WebviewWindow) -> Option<usize> {
    let handle = win.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as usize),
        RawWindowHandle::AppKit(h) => Some(h.ns_view.as_ptr() as usize),
        _ => None,
    }
}
