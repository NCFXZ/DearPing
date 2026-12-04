use dearping_core::domain::{
    AppLanguage, AppPreferences, AppStateSnapshot, CreateReminderInput, PopupPayload,
    PreferencesPatch, SendInstantPingInput, SyncSettings, UpdateProfileInput, UpdateReminderInput,
    UpdateState, UpsertContactInput,
};
use dearping_core::platform::{PlatformAdapter, PopupInputRegion, PopupLayout, SystemAppearance, WindowBackdrop};
use dearping_core::service::DearPingService;
use dearping_core::updater::GITHUB_RELEASES_PAGE;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, State};

pub struct SharedAppState {
    pub service: Arc<DearPingService>,
    pub adapter: Arc<dyn PlatformAdapter>,
    pub popover_pinned: AtomicBool,
    /// Native material actually applied to the popover window at startup.
    pub popover_backdrop: Mutex<WindowBackdrop>,
    /// Keep OS mutation, persistence and any rollback in one ordered operation.
    pub autostart_change: Arc<Mutex<()>>,
    /// Last `(language, dnd_enabled)` applied to the native tray so preference
    /// commands and state-change listeners never rebuild the menu twice.
    pub applied_tray_prefs: Mutex<Option<(AppLanguage, bool)>>,
}

#[tauri::command]
pub fn get_app_state(state: State<'_, SharedAppState>) -> AppStateSnapshot {
    let mut snap = state.service.get_snapshot();
    snap.autostart_enabled = state.adapter.is_autostart_enabled();
    snap
}

/// System accent colour, transparency preference and the effective popover window material.
#[derive(serde::Serialize)]
pub struct SystemAppearanceResponse {
    #[serde(flatten)]
    appearance: SystemAppearance,
    popup_capture_supported: bool,
    screen_share_suppression_supported: bool,
    autostart_supported: bool,
    platform: &'static str,
}

#[tauri::command]
pub fn get_system_appearance(state: State<'_, SharedAppState>) -> SystemAppearanceResponse {
    let mut appearance = state.adapter.system_appearance();
    appearance.window_backdrop = state
        .popover_backdrop
        .lock()
        .map(|b| *b)
        .unwrap_or(WindowBackdrop::None);
    SystemAppearanceResponse {
        appearance,
        popup_capture_supported: state.adapter.supports_popup_capture(),
        screen_share_suppression_supported: state.adapter.supports_screen_share_suppression(),
        autostart_supported: state.adapter.supports_autostart(),
        platform: state.adapter.platform_name(),
    }
}

#[tauri::command]
pub fn get_active_popup(state: State<'_, SharedAppState>) -> Option<PopupPayload> {
    state.service.get_active_popup()
}

#[tauri::command]
pub fn set_popup_input_region(
    window: tauri::WebviewWindow,
    state: State<'_, SharedAppState>,
    region: PopupInputRegion,
) -> Result<(), String> {
    if window.label() != "popup" { return Err("Popup input geometry belongs to the popup window".into()); }
    if !crate::uses_reference_popup(&*state.adapter) { return Ok(()); }
    // This canvas is configured non-resizable. Read its logical config rather
    // than round-trip to WindowServer twice for every animation sample.
    let config = window.app_handle().config();
    let canvas = config.app.windows.iter().find(|w| w.label == "popup")
        .ok_or_else(|| "Popup canvas is not configured".to_string())?;
    if !region.is_valid_for_canvas(canvas.width, canvas.height) {
        return Err("Invalid popup input geometry".into());
    }
    state.adapter.set_popup_input_region(&region);
    Ok(())
}

#[tauri::command]
pub fn present_next_pending_popup(
    state: State<'_, SharedAppState>,
    expected: dearping_core::domain::NotificationRef,
) -> Result<bool, String> {
    if !crate::uses_reference_popup(&*state.adapter) { return Ok(false); }
    state.service.present_next_pending_popup(expected)
}

#[tauri::command]
pub fn popup_layout(state: State<'_, SharedAppState>) -> PopupLayout {
    state.adapter.popup_layout()
}

#[tauri::command]
pub fn create_reminder(
    state: State<'_, SharedAppState>,
    input: CreateReminderInput,
) -> Result<AppStateSnapshot, String> {
    state.service.create_reminder(input)
}

#[tauri::command]
pub fn toggle_reminder(
    state: State<'_, SharedAppState>,
    reminder_id: String,
    enabled: bool,
) -> Result<AppStateSnapshot, String> {
    state.service.toggle_reminder(&reminder_id, enabled)
}

#[tauri::command]
pub fn update_reminder(
    state: State<'_, SharedAppState>,
    input: UpdateReminderInput,
) -> Result<AppStateSnapshot, String> {
    state.service.update_reminder(input)
}

#[tauri::command]
pub fn delete_reminder(
    state: State<'_, SharedAppState>,
    reminder_id: String,
) -> Result<AppStateSnapshot, String> {
    state.service.delete_reminder(&reminder_id)
}

#[tauri::command]
pub fn delete_history(state: State<'_, SharedAppState>, id: String) -> Result<AppStateSnapshot, String> {
    state.service.delete_history(id)
}

#[tauri::command]
pub fn send_instant_ping(
    state: State<'_, SharedAppState>,
    input: SendInstantPingInput,
) -> Result<AppStateSnapshot, String> {
    state.service.send_instant_ping(input)
}

#[tauri::command]
pub fn update_profile(
    state: State<'_, SharedAppState>,
    input: UpdateProfileInput,
) -> Result<AppStateSnapshot, String> {
    state.service.update_profile(input)
}

#[tauri::command]
pub fn upsert_contact(
    state: State<'_, SharedAppState>,
    input: UpsertContactInput,
) -> Result<AppStateSnapshot, String> {
    state.service.upsert_contact(input)
}

#[tauri::command]
pub fn delete_contact(
    state: State<'_, SharedAppState>,
    contact_id: String,
) -> Result<AppStateSnapshot, String> {
    state.service.delete_contact(&contact_id)
}

#[tauri::command]
pub fn send_contact_request(
    state: State<'_, SharedAppState>,
    input: dearping_core::domain::SendContactRequestInput,
) -> Result<AppStateSnapshot, String> {
    state.service.send_contact_request(input)
}

#[tauri::command]
pub fn accept_contact_request(
    state: State<'_, SharedAppState>,
    request_id: String,
    name: Option<String>,
) -> Result<AppStateSnapshot, String> {
    state.service.accept_contact_request_as(&request_id, name.as_deref())
}

#[tauri::command]
pub fn ignore_contact_request(state: State<'_, SharedAppState>, request_id: String) -> Result<AppStateSnapshot, String> {
    state.service.ignore_contact_request(&request_id)
}

#[tauri::command]
pub fn reset_friend_code(state: State<'_, SharedAppState>) -> Result<AppStateSnapshot, String> {
    state.service.reset_friend_code()
}

#[tauri::command]
pub fn generate_pairing_code(state: State<'_, SharedAppState>) -> String {
    state.service.generate_pairing_code()
}

#[tauri::command]
pub fn update_sync_settings(
    state: State<'_, SharedAppState>,
    settings: SyncSettings,
) -> Result<AppStateSnapshot, String> {
    state.service.update_sync_settings(settings)
}

#[tauri::command]
pub async fn set_autostart_enabled(
    state: State<'_, SharedAppState>,
    enabled: bool,
) -> Result<AppStateSnapshot, String> {
    let service = state.service.clone();
    let adapter = state.adapter.clone();
    let autostart_change = state.autostart_change.clone();
    tokio::task::spawn_blocking(move || {
        let _change = autostart_change
            .lock()
            .map_err(|_| "autostart_change_failed".to_string())?;
        set_autostart_transaction(&service, &*adapter, enabled)
    })
    .await
    .map_err(|_| "autostart_change_failed".to_string())?
}

pub(crate) fn set_autostart_transaction(
    service: &DearPingService,
    adapter: &dyn PlatformAdapter,
    enabled: bool,
) -> Result<AppStateSnapshot, String> {
    if !adapter.supports_autostart() { return Err("autostart_unavailable".into()); }
    let previous = adapter.is_autostart_enabled();
    adapter.set_autostart_enabled(enabled).map_err(|error| {
        tracing::warn!(%error, "Could not change launch at startup");
        "autostart_change_failed".to_string()
    })?;
    match service.set_autostart_flag(enabled) {
        Ok(snapshot) => Ok(snapshot),
        Err(error) => {
            tracing::warn!(%error, "Could not save launch-at-startup preference");
            if let Err(restore_error) = adapter.set_autostart_enabled(previous) {
                tracing::error!(%restore_error, "Could not restore launch-at-startup state after save failure");
                return Err("autostart_restore_failed".into());
            }
            Err("autostart_save_failed".into())
        }
    }
}

#[tauri::command]
pub async fn update_preferences(
    app: AppHandle,
    state: State<'_, SharedAppState>,
    preferences: AppPreferences,
) -> Result<AppStateSnapshot, String> {
    let service = state.service.clone();
    let (prev, snap) = tokio::task::spawn_blocking(move || {
        let prev = service.get_snapshot().preferences;
        let snap = service.update_preferences(preferences)?;
        Ok::<_, String>((prev, snap))
    })
    .await
    .map_err(|e| e.to_string())??;
    apply_preference_side_effects(&app, &state, &prev, &snap);
    Ok(snap)
}

#[tauri::command]
pub async fn patch_preferences(
    app: AppHandle,
    state: State<'_, SharedAppState>,
    patch: PreferencesPatch,
) -> Result<AppStateSnapshot, String> {
    let service = state.service.clone();
    let (prev, snap) = tokio::task::spawn_blocking(move || {
        let prev = service.get_snapshot().preferences;
        let snap = service.patch_preferences(patch)?;
        Ok::<_, String>((prev, snap))
    })
    .await
    .map_err(|e| e.to_string())??;
    apply_preference_side_effects(&app, &state, &prev, &snap);
    Ok(snap)
}

fn apply_preference_side_effects(
    app: &AppHandle,
    state: &SharedAppState,
    prev: &AppPreferences,
    snap: &AppStateSnapshot,
) {
    let preferences = &snap.preferences;
    if prev.theme_mode != preferences.theme_mode {
        let app_clone = app.clone();
        let _ = app.run_on_main_thread(move || {
            let mode = app_clone
                .state::<SharedAppState>()
                .service
                .get_snapshot()
                .preferences
                .theme_mode;
            crate::apply_window_theme(&app_clone, mode);
        });
    }
    if prev.language != preferences.language || prev.dnd_enabled != preferences.dnd_enabled {
        let app_clone = app.clone();
        let _ = app.run_on_main_thread(move || {
            let state = app_clone.state::<SharedAppState>();
            crate::apply_tray_language(&app_clone, &*state.adapter);
        });
    }
    if prev.hide_popup_when_screen_sharing != preferences.hide_popup_when_screen_sharing {
        crate::apply_popup_capture_exclusion(app);
    }
    if !prev.auto_download_updates
        && preferences.auto_download_updates
        && snap.update_status.state == UpdateState::Available
    {
        crate::spawn_update_download(state.service.clone(), state.adapter.clone());
    }
}

#[tauri::command]
pub fn check_for_updates(state: State<'_, SharedAppState>) -> AppStateSnapshot {
    crate::spawn_update_check(state.service.clone(), state.adapter.clone(), true);
    state.service.get_snapshot()
}

#[tauri::command]
pub fn download_update(state: State<'_, SharedAppState>) -> AppStateSnapshot {
    crate::spawn_update_download(state.service.clone(), state.adapter.clone());
    state.service.get_snapshot()
}

#[tauri::command]
pub fn install_update(app: AppHandle, state: State<'_, SharedAppState>) -> Result<(), String> {
    let status = state.service.get_update_status();
    if status.state == UpdateState::ReadyToInstall {
      if let Some(ref path_str) = status.downloaded_path {
        let path = Path::new(path_str);
        let expected_dir = state.adapter.app_data_dir().join("updates").canonicalize().map_err(|_| "Update directory no longer exists")?;
        let canonical = path.canonicalize().map_err(|_| "Update file no longer exists")?;
        if canonical.parent() != Some(expected_dir.as_path()) || canonical.file_name().and_then(|n| n.to_str()) != status.asset_name.as_deref() || !canonical.is_file() {
            return Err("Update path is outside the verified download directory".into());
        }
        {
            let should_exit = state.adapter.install_update_file(&canonical)?;
            if should_exit {
                app.exit(0);
            }
            return Ok(());
        }
      }
    }
    let url = status
        .release_url
        .as_deref()
        .unwrap_or(GITHUB_RELEASES_PAGE);
    if !dearping_core::updater::is_trusted_release_page(url) { return Err("Untrusted release page".into()); }
    state.adapter.open_external_url(url)
}

#[tauri::command]
pub fn preview_popup(
    state: State<'_, SharedAppState>,
    reminder_id: Option<String>,
) -> PopupPayload {
    state.service.trigger_preview_popup(reminder_id)
}

#[tauri::command]
pub fn acknowledge_popup(state: State<'_, SharedAppState>, expected: Option<dearping_core::domain::NotificationRef>) -> Result<AppStateSnapshot, String> {
    state.service.acknowledge_popup_for(expected)
}

#[tauri::command]
pub fn snooze_popup(
    state: State<'_, SharedAppState>,
    minutes: Option<i64>,
    expected: Option<dearping_core::domain::NotificationRef>,
) -> Result<AppStateSnapshot, String> {
    state.service.snooze_popup_for(minutes, expected)
}

#[tauri::command]
pub fn create_my_device_code(state: State<'_, SharedAppState>, device_name: String) -> Result<String, String> {
    state.service.create_my_device_code(device_name)
}

#[tauri::command]
pub fn join_my_devices(state: State<'_, SharedAppState>, code: String, device_name: String) -> Result<AppStateSnapshot, String> {
    state.service.join_my_devices(code, device_name)
}

#[tauri::command]
pub fn rename_my_device(state: State<'_, SharedAppState>, device_name: String) -> Result<AppStateSnapshot, String> {
    state.service.rename_my_device(device_name)
}

#[tauri::command]
pub fn remove_my_device(state: State<'_, SharedAppState>, device_id: String) -> Result<AppStateSnapshot, String> {
    state.service.remove_my_device(device_id)
}

#[tauri::command]
pub fn set_popover_pinned(state: State<'_, SharedAppState>, pinned: bool) {
    state.popover_pinned.store(pinned, Ordering::Relaxed);
    state.adapter.set_popover_pinned_raw(pinned);
}

#[tauri::command]
pub fn hide_popover(app: AppHandle, state: State<'_, SharedAppState>) {
    if let Some(win) = app.get_webview_window("main") {
        crate::hide_main_popover(&win, &*state.adapter);
    }
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    crate::request_quit(&app);
}

#[cfg(test)]
mod autostart_tests {
    use super::*;
    use dearping_core::domain::PersistedState;
    use dearping_core::platform::{TrayRect, WindowPosition};
    use dearping_core::storage::{StateStore, StorageError};
    use dearping_core::sync::NoopSyncTransport;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicUsize;

    struct TestStore {
        saved: Mutex<PersistedState>,
        fail: AtomicBool,
        writes: AtomicUsize,
    }

    impl StateStore for TestStore {
        fn load(&self) -> Result<PersistedState, StorageError> { Ok(self.saved.lock().unwrap().clone()) }
        fn save(&self, state: &PersistedState) -> Result<(), StorageError> {
            self.writes.fetch_add(1, Ordering::SeqCst);
            if self.fail.load(Ordering::SeqCst) {
                return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "test store is read-only").into());
            }
            *self.saved.lock().unwrap() = state.clone();
            Ok(())
        }
    }

    struct TestAdapter {
        enabled: AtomicBool,
        calls: Mutex<Vec<bool>>,
        fail_on_call: Option<usize>,
    }

    impl TestAdapter {
        fn new(enabled: bool, fail_on_call: Option<usize>) -> Self {
            Self { enabled: AtomicBool::new(enabled), calls: Mutex::new(Vec::new()), fail_on_call }
        }
    }

    impl PlatformAdapter for TestAdapter {
        fn platform_name(&self) -> &'static str { "test" }
        fn app_data_dir(&self) -> PathBuf { panic!("autostart tests must not access real application data") }
        fn compute_popover_position(&self, _: Option<TrayRect>, _: u32, _: u32, _: f64, _: u32, _: u32) -> WindowPosition { WindowPosition { x: 0, y: 0 } }
        fn compute_popup_position(&self, _: u32, _: f64, _: u32) -> WindowPosition { WindowPosition { x: 0, y: 0 } }
        fn configure_popup_window_raw(&self, _: usize) {}
        fn configure_popover_window_raw(&self, _: usize) {}
        fn is_autostart_enabled(&self) -> bool { self.enabled.load(Ordering::SeqCst) }
        fn set_autostart_enabled(&self, enabled: bool) -> Result<(), String> {
            let mut calls = self.calls.lock().unwrap();
            calls.push(enabled);
            if self.fail_on_call == Some(calls.len()) { return Err("test OS denied startup change".into()); }
            self.enabled.store(enabled, Ordering::SeqCst);
            Ok(())
        }
    }

    fn fixture(enabled: bool) -> (DearPingService, Arc<TestStore>) {
        let mut persisted = PersistedState::new_default();
        persisted.autostart_enabled = enabled;
        let store = Arc::new(TestStore { saved: Mutex::new(persisted), fail: AtomicBool::new(false), writes: AtomicUsize::new(0) });
        let service = DearPingService::new(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
        (service, store)
    }

    #[test]
    fn save_failure_restores_both_enable_and_disable_os_changes_without_emitting_success() {
        for previous in [false, true] {
            let (service, store) = fixture(previous);
            let adapter = TestAdapter::new(previous, None);
            let mut events = service.subscribe();
            store.fail.store(true, Ordering::SeqCst);
            assert_eq!(set_autostart_transaction(&service, &adapter, !previous).unwrap_err(), "autostart_save_failed");
            assert_eq!(adapter.is_autostart_enabled(), previous);
            assert_eq!(service.get_snapshot().autostart_enabled, previous);
            assert_eq!(store.saved.lock().unwrap().autostart_enabled, previous);
            assert_eq!(*adapter.calls.lock().unwrap(), vec![!previous, previous]);
            assert!(events.try_recv().is_err());
        }
    }

    #[test]
    fn successful_change_updates_the_os_service_and_persisted_preference() {
        for previous in [false, true] {
            let (service, store) = fixture(previous);
            let adapter = TestAdapter::new(previous, None);
            let snapshot = set_autostart_transaction(&service, &adapter, !previous).unwrap();
            assert_eq!(snapshot.autostart_enabled, !previous);
            assert_eq!(adapter.is_autostart_enabled(), !previous);
            assert_eq!(store.saved.lock().unwrap().autostart_enabled, !previous);
            assert_eq!(*adapter.calls.lock().unwrap(), vec![!previous]);
        }
    }

    #[test]
    fn os_failure_does_not_save_a_preference_the_system_did_not_apply() {
        let (service, store) = fixture(false);
        let adapter = TestAdapter::new(false, Some(1));
        let previous_writes = store.writes.load(Ordering::SeqCst);
        assert_eq!(set_autostart_transaction(&service, &adapter, true).unwrap_err(), "autostart_change_failed");
        assert_eq!(store.writes.load(Ordering::SeqCst), previous_writes);
        assert!(!adapter.is_autostart_enabled());
        assert!(!service.get_snapshot().autostart_enabled);
    }

    #[test]
    fn rollback_failure_has_a_distinct_error_and_never_claims_success() {
        let (service, store) = fixture(false);
        let adapter = TestAdapter::new(false, Some(2));
        store.fail.store(true, Ordering::SeqCst);
        assert_eq!(set_autostart_transaction(&service, &adapter, true).unwrap_err(), "autostart_restore_failed");
        assert!(adapter.is_autostart_enabled());
        assert!(!service.get_snapshot().autostart_enabled);
        assert!(!store.saved.lock().unwrap().autostart_enabled);
        assert_eq!(*adapter.calls.lock().unwrap(), vec![true, false]);
    }

    #[test]
    fn rollback_restores_the_observed_os_setting_even_if_the_saved_flag_was_stale() {
        let (service, store) = fixture(true);
        let adapter = TestAdapter::new(false, None);
        store.fail.store(true, Ordering::SeqCst);
        assert_eq!(set_autostart_transaction(&service, &adapter, true).unwrap_err(), "autostart_save_failed");
        assert!(!adapter.is_autostart_enabled());
        assert!(service.get_snapshot().autostart_enabled);
        assert_eq!(*adapter.calls.lock().unwrap(), vec![true, false]);
    }
}
