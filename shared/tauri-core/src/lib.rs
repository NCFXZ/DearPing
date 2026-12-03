pub mod commands;

use commands::SharedAppState;
use dearping_core::domain::{AppLanguage, PopupPayload, ThemeMode, UpdateState, UpdateStatusInfo};
use dearping_core::platform::{PlatformAdapter, TrayRect, WindowBackdrop, WindowPosition};
use dearping_core::service::{DearPingService, ServiceEvent};
use dearping_core::storage::{JsonFileStore, StateStore};
use dearping_core::sync::SyncTransport;
use dearping_core::sync::mqtt::MqttSyncTransport;
use dearping_core::updater::{check_github_latest_release, download_release_asset};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::{Effect, EffectState, EffectsBuilder};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewWindow, WindowEvent};
use tokio::sync::mpsc;

pub const EVENT_STATE_CHANGED: &str = "dearping://state";
pub const EVENT_POPUP_TRIGGERED: &str = "dearping://popup";
pub const EVENT_POPUP_DISMISSED: &str = "dearping://popup-dismiss";

static POPUP_WARMED: AtomicBool = AtomicBool::new(false);
static UPDATE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// Subscribe before native setup mutations or the inbound MQTT bridge can emit events.
/// The receiver buffers early retained friend requests until native forwarding is ready.
fn service_with_events(
    store: Arc<dyn StateStore>, transport: Arc<dyn SyncTransport>,
) -> Result<(Arc<DearPingService>, tokio::sync::broadcast::Receiver<ServiceEvent>), String> {
    let service = Arc::new(DearPingService::new(store, transport)?);
    let events = service.subscribe();
    Ok((service, events))
}

pub fn run(context: tauri::Context, adapter: Arc<dyn PlatformAdapter>) {
    tauri::Builder::default()
        .plugin(tauri::plugin::Builder::<tauri::Wry, ()>::new("navigation-guard")
            .on_navigation(|_, url| allowed_app_navigation(url))
            .build())
        .setup(move |app| {
            let data_path = adapter.app_data_dir().join("state.json");
            let first_launch = !data_path.exists();
            let store = Arc::new(JsonFileStore::new(data_path));

            let (inbound_tx, mut inbound_rx) = mpsc::unbounded_channel();
            let transport = tauri::async_runtime::block_on(async {
                Arc::new(MqttSyncTransport::spawn(inbound_tx))
            });
            let (service, mut events_rx) = service_with_events(store, transport)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;

            // Apply the default once; later launches respect changes made in the app or OS.
            if first_launch {
                match commands::set_autostart_transaction(&service, &*adapter, true) {
                    Ok(_) => {}
                    Err(error) if error == "autostart_change_failed" => {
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

            let shared_state = SharedAppState {
                service: service.clone(),
                adapter: adapter.clone(),
                popover_pinned: AtomicBool::new(false),
                popover_backdrop: Mutex::new(WindowBackdrop::None),
                autostart_change: Mutex::new(()),
            };
            app.manage(shared_state);

            let initial_prefs = service.get_snapshot().preferences;

            // Configure native styles for both windows via the platform adapter
            if let Some(main_win) = app.get_webview_window("main") {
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
                    if let WindowEvent::Focused(false) = event {
                        let state = app_handle_for_blur.state::<SharedAppState>();
                        if !state.popover_pinned.load(Ordering::Relaxed) {
                            if let Some(w) = app_handle_for_blur.get_webview_window("main") {
                                let _ = w.hide();
                            }
                        }
                    }
                });
            }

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
                let _ = popup_win.show();
                let popup_warm_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(320)).await;
                    let state = popup_warm_handle.state::<SharedAppState>();
                    if state.service.get_active_popup().is_none() {
                        if let Some(w) = popup_warm_handle.get_webview_window("popup") {
                            let _ = w.hide();
                        }
                    }
                    POPUP_WARMED.store(true, Ordering::Relaxed);
                });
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

            // Periodic scheduler loop (every 2 seconds), also tracking screen-share suppression for backlog flushing
            let svc_sched = service.clone();
            let adapter_sched = adapter.clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(Duration::from_secs(2));
                loop {
                    ticker.tick().await;
                    let hide_on_share = svc_sched
                        .get_snapshot()
                        .preferences
                        .hide_popup_when_screen_sharing;
                    let suppressed =
                        hide_on_share && adapter_sched.is_screen_sharing_or_presenting();
                    svc_sched.set_runtime_suppressed(suppressed);
                    svc_sched.tick_scheduler();
                }
            });

            // Background GitHub Releases update check shortly after startup (zero startup latency impact)
            let svc_update = service.clone();
            let adapter_update = adapter.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(5)).await;
                spawn_update_check(svc_update, adapter_update, true);
            });

            // Forward service events to Tauri windows and show/hide top popup
            let app_handle_events = app.handle().clone();
            let adapter_events = adapter.clone();
            let service_events = service.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match events_rx.recv().await {
                        Ok(ServiceEvent::StateChanged(snapshot)) => {
                            let _ = app_handle_events.emit(EVENT_STATE_CHANGED, snapshot);
                        }
                        Ok(ServiceEvent::PopupTriggered(payload)) => {
                            let hide_on_share = service_events
                                .get_snapshot()
                                .preferences
                                .hide_popup_when_screen_sharing;
                            if !payload.is_preview
                                && hide_on_share
                                && adapter_events.is_screen_sharing_or_presenting()
                            {
                                service_events.set_runtime_suppressed(true);
                                service_events.requeue_active_popup();
                            } else {
                                show_top_popup(
                                    &app_handle_events,
                                    &*adapter_events,
                                    &payload,
                                    hide_on_share,
                                );
                            }
                        }
                        Ok(ServiceEvent::PopupDismissed) => {
                            let _ = app_handle_events.emit(EVENT_POPUP_DISMISSED, ());
                            let app_clone = app_handle_events.clone();
                            tauri::async_runtime::spawn(async move {
                                tokio::time::sleep(Duration::from_millis(440)).await;
                                let state = app_clone.state::<SharedAppState>();
                                if state.service.get_active_popup().is_none() {
                                    if let Some(w) = app_clone.get_webview_window("popup") {
                                        let _ = w.hide();
                                    }
                                }
                            });
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_state,
            commands::get_system_appearance,
            commands::get_active_popup,
            commands::create_reminder,
            commands::toggle_reminder,
            commands::update_reminder,
            commands::delete_reminder,
            commands::delete_history,
            commands::send_instant_ping,
            commands::update_profile,
            commands::upsert_contact,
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
            commands::preview_popup,
            commands::acknowledge_popup,
            commands::snooze_popup,
            commands::set_popover_pinned,
            commands::hide_popover,
            commands::quit_app,
        ])
        .run(context)
        .expect("error while running DearPing");
}

fn allowed_app_navigation(url: &tauri::Url) -> bool {
    if !url.username().is_empty() || url.password().is_some() { return false; }
    let app_origin = url.host_str() == Some("localhost") && url.scheme() == "tauri" && url.port().is_none()
        || url.host_str() == Some("tauri.localhost") && matches!(url.scheme(), "http" | "https") && url.port().is_none();
    let dev_origin = cfg!(debug_assertions) && url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1")) && url.port() == Some(1420);
    app_origin || dev_origin
}

#[cfg(test)]
mod navigation_tests {
    use super::{allowed_app_navigation, tray_labels, tray_in_monitor, position_on_screen, popup_delivery_is_current, AppLanguage, PopupPayload, TrayRect, WindowPosition, PhysicalPosition};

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
            auto_expand:true, is_preview:false, queued_remaining:0, is_daily_reminder:true, relation:None,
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
    fn embedded_windows_never_navigate_to_remote_or_credentialed_pages() {
        for raw in ["tauri://localhost/index.html#popup", "http://tauri.localhost/index.html", "https://tauri.localhost/"] {
            assert!(allowed_app_navigation(&raw.parse().unwrap()), "{raw}");
        }
        for raw in ["https://github.com/NCFXZ/DearPing", "https://evil.test/", "tauri://localhost.evil/", "http://tauri.localhost.evil/", "http://user@tauri.localhost/", "https://tauri.localhost:8443/", "file:///C:/Windows/test.html", "data:text/html,hello"] {
            assert!(!allowed_app_navigation(&raw.parse().unwrap()), "{raw}");
        }
        assert_eq!(allowed_app_navigation(&"http://127.0.0.1:1420/".parse().unwrap()), cfg!(debug_assertions));
        assert!(!allowed_app_navigation(&"http://127.0.0.1:1430/".parse().unwrap()));
    }
}

fn setup_tray(app: &AppHandle, adapter: Arc<dyn PlatformAdapter>) -> tauri::Result<()> {
    let language = app.state::<SharedAppState>().service.get_snapshot().preferences.language;
    let menu = build_tray_menu(app, language, adapter.system_locale().as_deref())?;

    let mut builder = TrayIconBuilder::with_id("dearping-tray")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("DearPing · 心念");

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    let adapter_for_click = adapter.clone();
    builder
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => {
                if let Some(win) = app.get_webview_window("main") {
                    let state = app.state::<SharedAppState>();
                    position_popover_window(&win, &*state.adapter, None);
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
            "preview" => {
                let state = app.state::<SharedAppState>();
                state.service.trigger_preview_popup(None);
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(move |tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    let visible = win.is_visible().unwrap_or(false);
                    if visible {
                        let _ = win.hide();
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
                        position_popover_window(&win, &*adapter_for_click, Some(tray_rect));
                        let _ = win.show();
                        let _ = win.set_focus();
                    }
                }
            }
        })
        .build(app)?;

    Ok(())
}

fn tray_labels(language: AppLanguage, locale: Option<&str>) -> [&'static str; 3] {
    let locale = locale.unwrap_or("en").to_ascii_lowercase();
    let language = if language != AppLanguage::Auto { language }
        else if locale.starts_with("zh-tw") || locale.starts_with("zh-hk") || locale.starts_with("zh-mo") || locale.starts_with("zh-hant") { AppLanguage::ZhTw }
        else if locale.starts_with("zh") { AppLanguage::ZhCn } else { AppLanguage::En };
    match language {
        AppLanguage::ZhCn => ["打开心念面板", "预览顶部提醒弹窗", "退出心念"],
        AppLanguage::ZhTw => ["打開心念面板", "預覽頂部提醒彈窗", "結束心念"],
        _ => ["Open DearPing", "Preview Notification", "Quit DearPing"],
    }
}

fn build_tray_menu(app: &AppHandle, language: AppLanguage, locale: Option<&str>) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let labels = tray_labels(language, locale);
    let show = MenuItemBuilder::with_id("open", labels[0]).build(app)?;
    let preview = MenuItemBuilder::with_id("preview", labels[1]).build(app)?;
    let quit = MenuItemBuilder::with_id("quit", labels[2]).build(app)?;
    MenuBuilder::new(app).items(&[&show, &preview, &quit]).build()
}

pub(crate) fn apply_tray_language(app: &AppHandle, language: AppLanguage, adapter: &dyn PlatformAdapter) {
    if let Some(tray) = app.tray_by_id("dearping-tray") {
        match build_tray_menu(app, language, adapter.system_locale().as_deref()) {
            Ok(menu) => { let _ = tray.set_menu(Some(menu)); }
            Err(error) => tracing::warn!(%error, "Could not update tray language"),
        }
    }
}

/// Applies the platform's native material (Acrylic / vibrancy) behind the transparent popover
/// webview. Skipped when the user asked the OS to reduce transparency.
fn apply_popover_backdrop(win: &WebviewWindow, adapter: &dyn PlatformAdapter) -> WindowBackdrop {
    let appearance = adapter.system_appearance();
    if appearance.reduce_transparency {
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

pub(crate) fn apply_popup_capture_exclusion(
    app: &AppHandle,
    adapter: &dyn PlatformAdapter,
    excluded: bool,
) {
    if let Some(win) = app.get_webview_window("popup") {
        if let Some(raw) = extract_raw_window_handle(&win) {
            adapter.set_popup_capture_excluded(raw, excluded);
        }
    }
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
    if UPDATE_IN_FLIGHT
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    let prev = service.get_update_status();
    let current_version = prev.current_version.clone();
    service.set_update_status(UpdateStatusInfo {
        state: UpdateState::Checking,
        error: None,
        ..prev
    });

    tauri::async_runtime::spawn(async move {
        let check_res =
            check_github_latest_release(&current_version, adapter.platform_name()).await;
        let checked_at = now_epoch_ms();

        let should_download = match check_res {
            Ok(info) if info.has_update => {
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
        UPDATE_IN_FLIGHT.store(false, Ordering::SeqCst);
    });
}

pub(crate) fn spawn_update_download(
    service: Arc<DearPingService>,
    adapter: Arc<dyn PlatformAdapter>,
) {
    if UPDATE_IN_FLIGHT
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    tauri::async_runtime::spawn(async move {
        run_update_download_inner(service, adapter).await;
        UPDATE_IN_FLIGHT.store(false, Ordering::SeqCst);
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
    service.set_update_status(UpdateStatusInfo {
        state: UpdateState::Downloading,
        downloaded_bytes: 0,
        error: None,
        ..status.clone()
    });

    let svc_for_prog = service.clone();
    let base_status = status.clone();
    let download_res = download_release_asset(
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
        Ok(path) => {
            let cur = service.get_update_status();
            service.set_update_status(UpdateStatusInfo {
                state: UpdateState::ReadyToInstall,
                downloaded_path: Some(path.to_string_lossy().to_string()),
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

fn show_top_popup(
    app: &AppHandle,
    adapter: &dyn PlatformAdapter,
    payload: &PopupPayload,
    exclude_from_capture: bool,
) {
    if let Some(win) = app.get_webview_window("popup") {
        position_popup_window(&win, adapter);
        if let Some(raw) = extract_raw_window_handle(&win) {
            adapter.configure_popup_window_raw(raw);
            adapter.set_popup_capture_excluded(raw, exclude_from_capture);
        }
        let was_visible = win.is_visible().unwrap_or(false);
        let _ = win.show();

        // Give Windows DWM + WebView2 compositor 1–2 frames to wake up before starting frame 0
        // of the Dynamic Island spring animation so there is zero cold-start stutter.
        let delay_ms = if was_visible {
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
            if popup_delivery_is_current(active.as_ref(), &payload_clone) {
                let _ = win_clone.emit(EVENT_POPUP_TRIGGERED, active.unwrap());
            }
        });
    }
}

fn position_popover_window(
    win: &WebviewWindow,
    adapter: &dyn PlatformAdapter,
    tray_rect: Option<TrayRect>,
) {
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

fn position_popup_window(win: &WebviewWindow, adapter: &dyn PlatformAdapter) {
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
