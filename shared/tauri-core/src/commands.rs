use dearping_core::domain::{
    AppLanguage, AppPreferences, AppStateSnapshot, CreateReminderInput, PatchContactInput,
    PatchReminderInput, PopupPayload,
    PreferencesPatch, SendInstantPingInput, SyncSettings, UpdateProfileInput, UpdateReminderInput,
    UpdateState, UpdateStatusInfo, UpsertContactInput,
};
use dearping_core::platform::{PlatformAdapter, PopupInputRegion, PopupLayout, SystemAppearance, WindowBackdrop};
use dearping_core::service::DearPingService;
use dearping_core::updater::GITHUB_RELEASES_PAGE;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, State};

pub struct SharedAppState {
    pub service: Arc<DearPingService>,
    pub adapter: Arc<dyn PlatformAdapter>,
    pub native_updater_started: bool,
    pub popover_pinned: AtomicBool,
    /// Native material actually applied to the popover window at startup.
    pub popover_backdrop: Mutex<WindowBackdrop>,
    /// Keep OS mutation, persistence and any rollback in one ordered operation.
    pub autostart_change: Arc<Mutex<()>>,
    /// Keep global hotkey registration, persistence and rollback serialized.
    pub shortcut_change: Arc<Mutex<()>>,
    /// Last `(language, dnd_enabled)` applied to the native tray so preference
    /// commands and state-change listeners never rebuild the menu twice.
    pub applied_tray_prefs: Mutex<Option<(AppLanguage, bool)>>,
}

#[derive(serde::Serialize)]
pub struct ClientSnapshot {
    #[serde(flatten)]
    snapshot: AppStateSnapshot,
    #[serde(skip_serializing_if = "Option::is_none")]
    paired_contact_ids: Option<Vec<String>>,
}

impl ClientSnapshot {
    pub(crate) fn redacted(mut snapshot: AppStateSnapshot) -> Self {
        let mut paired_contact_ids = Vec::new();
        for contact in &mut snapshot.contacts {
            if !contact.pairing_secret.trim().is_empty() && contact.pending_request.is_none() {
                paired_contact_ids.push(contact.id.clone());
            }
            contact.pairing_secret.clear();
        }
        snapshot.sync_settings.username = None;
        snapshot.sync_settings.password = None;
        Self { snapshot, paired_contact_ids: Some(paired_contact_ids) }
    }

    fn for_window(snapshot: AppStateSnapshot, window: &tauri::WebviewWindow) -> Self {
        if window.label() == "main" {
            Self { snapshot, paired_contact_ids: None }
        } else {
            Self::redacted(snapshot)
        }
    }
}

#[tauri::command]
pub fn get_app_state(window: tauri::WebviewWindow, state: State<'_, SharedAppState>) -> ClientSnapshot {
    ClientSnapshot::for_window(state.service.get_snapshot(), &window)
}

#[tauri::command]
pub fn get_sync_settings(state: State<'_, SharedAppState>) -> SyncSettings {
    state.service.get_snapshot().sync_settings
}

/// System accent colour, transparency preference and the effective popover window material.
#[derive(serde::Serialize)]
pub struct SystemAppearanceResponse {
    #[serde(flatten)]
    appearance: SystemAppearance,
    popup_capture_supported: bool,
    screen_share_suppression_supported: bool,
    autostart_supported: bool,
    global_shortcut_supported: bool,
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
        global_shortcut_supported: state.adapter.supports_global_shortcut(),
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
pub fn set_popup_focusable(
    window: tauri::WebviewWindow,
    state: State<'_, SharedAppState>,
    focusable: bool,
) -> Result<(), String> {
    if window.label() != "popup" {
        return Err("Popup focus belongs to the popup window".into());
    }
    state.adapter.set_popup_focusable(focusable);
    Ok(())
}

#[tauri::command]
pub fn get_quick_send_open() -> crate::QuickSendState {
    crate::quick_send_state()
}

#[tauri::command]
pub fn close_quick_send(window: tauri::WebviewWindow, revision: u64) -> Result<(), String> {
    if window.label() != "popup" {
        return Err("Quick send belongs to the popup window".into());
    }
    crate::mark_quick_send_closed(revision);
    Ok(())
}

#[tauri::command]
pub fn trigger_quick_send(app: AppHandle) {
    crate::toggle_quick_send_on_ui(&app);
}

#[tauri::command]
pub async fn set_shortcut_recording(state: State<'_, SharedAppState>, recording: bool) -> Result<(), String> {
    let service = state.service.clone();
    let adapter = state.adapter.clone();
    let shortcut_change = state.shortcut_change.clone();
    tokio::task::spawn_blocking(move || {
        let _guard = shortcut_change.lock().map_err(|_| "shortcut_registration_failed".to_string())?;
        if recording {
            adapter.suspend_quick_send_shortcut();
            Ok(())
        } else {
            restore_quick_send_shortcut(&service, &*adapter)
        }
    })
    .await
    .map_err(|error| error.to_string())?
}

pub(crate) fn restore_quick_send_shortcut(service: &DearPingService, adapter: &dyn PlatformAdapter) -> Result<(), String> {
    if !adapter.supports_global_shortcut() {
        return Ok(());
    }
    let preferences = service.get_snapshot().preferences;
    let shortcut = dearping_core::shortcut::parse_shortcut(&preferences.quick_send_shortcut)?;
    adapter.set_quick_send_shortcut(shortcut.as_ref())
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
    expected_recipient: Option<String>,
) -> Result<AppStateSnapshot, String> {
    state.service.create_reminder_for_recipient(input, expected_recipient.as_deref())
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
pub fn patch_reminder(
    state: State<'_, SharedAppState>,
    input: PatchReminderInput,
    expected_recipient: Option<String>,
) -> Result<AppStateSnapshot, String> {
    state.service.patch_reminder_for_recipient(input, expected_recipient.as_deref())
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
    expected_recipient: Option<String>,
) -> Result<AppStateSnapshot, String> {
    state.service.send_instant_ping_for_recipient(input, expected_recipient.as_deref())
}

#[tauri::command]
pub fn send_quick_ping(
    window: tauri::WebviewWindow,
    state: State<'_, SharedAppState>,
    input: SendInstantPingInput,
    revision: u64,
    expected_recipient: Option<String>,
) -> Result<ClientSnapshot, String> {
    if window.label() != "popup" || !crate::quick_send_state().is_open_at(revision) {
        return Err("Quick send session is no longer open".into());
    }
    state.service.send_quick_ping_for_recipient(input, expected_recipient.as_deref()).map(ClientSnapshot::redacted)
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
pub fn patch_contact(state: State<'_, SharedAppState>, input: PatchContactInput) -> Result<AppStateSnapshot, String> {
    state.service.patch_contact(input)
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
    window: tauri::WebviewWindow,
    state: State<'_, SharedAppState>,
    request_id: String,
    name: Option<String>,
) -> Result<ClientSnapshot, String> {
    state.service.accept_contact_request_as(&request_id, name.as_deref())
        .map(|snapshot| ClientSnapshot::for_window(snapshot, &window))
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
        if error == "autostart_requires_approval" { error } else { "autostart_change_failed".to_string() }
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
    apply_preferences_patch_command(&app, &state, preferences.into()).await
}

#[tauri::command]
pub async fn patch_preferences(
    app: AppHandle,
    state: State<'_, SharedAppState>,
    patch: PreferencesPatch,
) -> Result<AppStateSnapshot, String> {
    apply_preferences_patch_command(&app, &state, patch).await
}

async fn apply_preferences_patch_command(
    app: &AppHandle,
    state: &State<'_, SharedAppState>,
    patch: PreferencesPatch,
) -> Result<AppStateSnapshot, String> {
    let changes_automatic_updates = patch.auto_download_updates.is_some();
    let service = state.service.clone();
    let adapter = state.adapter.clone();
    let shortcut_change = state.shortcut_change.clone();
    let (prev, snap) = tokio::task::spawn_blocking(move || {
        let _shortcut_guard = if patch.quick_send_shortcut.is_some() {
            Some(shortcut_change.lock().map_err(|_| "shortcut_registration_failed".to_string())?)
        } else {
            None
        };
        patch_preferences_transaction(&service, &*adapter, patch)
    })
    .await
    .map_err(|e| e.to_string())??;
    apply_preference_side_effects(app, state, &prev, &snap, changes_automatic_updates);
    Ok(snap)
}

pub(crate) fn patch_preferences_transaction(
    service: &DearPingService,
    adapter: &dyn PlatformAdapter,
    mut patch: PreferencesPatch,
) -> Result<(AppPreferences, AppStateSnapshot), String> {
    let prev = service.get_snapshot().preferences;
    let mut applied_shortcut_change = false;
    let prev_parsed = dearping_core::shortcut::parse_shortcut(&prev.quick_send_shortcut).ok().flatten();
    if let Some(raw_shortcut) = patch.quick_send_shortcut.take() {
        let parsed = dearping_core::shortcut::parse_shortcut(&raw_shortcut)?;
        let normalized = parsed.map(|p| p.canonical_string()).unwrap_or_default();
        adapter.set_quick_send_shortcut(parsed.as_ref())?;
        applied_shortcut_change = true;
        patch.quick_send_shortcut = Some(normalized);
    }
    match service.patch_preferences(patch) {
        Ok(snap) => Ok((prev, snap)),
        Err(error) => {
            if applied_shortcut_change {
                let _ = adapter.set_quick_send_shortcut(prev_parsed.as_ref());
            }
            Err(error)
        }
    }
}

fn apply_preference_side_effects(
    app: &AppHandle,
    state: &SharedAppState,
    prev: &AppPreferences,
    snap: &AppStateSnapshot,
    changes_automatic_updates: bool,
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
    if state.native_updater_started && changes_automatic_updates {
        let app_on_main = app.clone();
        let _ = app.run_on_main_thread(move || {
            let state = app_on_main.state::<SharedAppState>();
            let enabled = state.service.get_snapshot().preferences.auto_download_updates;
            state.adapter.set_native_automatic_updates(enabled);
        });
    } else if !state.native_updater_started
        && !prev.auto_download_updates
        && preferences.auto_download_updates
        && snap.update_status.state == UpdateState::Available
    {
        crate::spawn_update_download(state.service.clone(), state.adapter.clone());
    }
}

#[tauri::command]
pub fn check_for_updates(state: State<'_, SharedAppState>) -> AppStateSnapshot {
    if state.native_updater_started {
        state.adapter.check_native_updates();
    } else {
        crate::spawn_update_check(state.service.clone(), state.adapter.clone(), true);
    }
    state.service.get_snapshot()
}

#[tauri::command]
pub fn download_update(state: State<'_, SharedAppState>) -> AppStateSnapshot {
    if state.native_updater_started {
        // The platform updater downloads; the island then offers installation.
        state.service.clear_update_notice();
        state.adapter.answer_native_update(true);
    } else {
        crate::spawn_update_download(state.service.clone(), state.adapter.clone());
    }
    state.service.get_snapshot()
}

/// Answers an update notice in the island: accept downloads or installs it,
/// `remind_days` (1, 3, 5 or 7) offers this version again after that many days.
#[tauri::command]
pub async fn resolve_update_notice(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, SharedAppState>,
    expected: dearping_core::domain::NotificationRef,
    accept: bool,
    remind_days: Option<u32>,
) -> Result<ClientSnapshot, String> {
    use dearping_core::service::UpdateNoticeKind;

    if accept == remind_days.is_some() { return Err("invalid_update_reminder".into()); }
    if state.native_updater_started {
        let service = state.service.clone();
        let adapter = state.adapter.clone();
        let (result, completed) = tokio::sync::oneshot::channel();
        // Validate the notification and deliver its answer in the same UI task
        // so a native callback cannot replace the offer between those steps.
        app.run_on_main_thread(move || {
            let response = service.resolve_update_notice(&expected, remind_days).map(|offer| {
                if let Some((kind, version)) = offer {
                    adapter.answer_native_update_notice(accept, &version, kind == UpdateNoticeKind::Ready);
                }
                ClientSnapshot::for_window(service.get_snapshot(), &window)
            });
            let _ = result.send(response);
        }).map_err(|error| error.to_string())?;
        return completed.await.map_err(|error| error.to_string())?;
    }

    let Some((kind, _)) = state.service.resolve_update_notice(&expected, remind_days)? else {
        return Ok(ClientSnapshot::for_window(state.service.get_snapshot(), &window));
    };
    let snapshot = ClientSnapshot::for_window(state.service.get_snapshot(), &window);
    if accept {
        match kind {
            UpdateNoticeKind::Available if state.adapter.supports_in_app_updates() => {
                crate::spawn_update_download(state.service.clone(), state.adapter.clone());
            }
            // Without an in-app installer both stages continue on the release page.
            _ => install_update(app, state).await?,
        }
    }
    Ok(snapshot)
}

#[tauri::command]
pub async fn install_update(app: AppHandle, state: State<'_, SharedAppState>) -> Result<(), String> {
    if state.native_updater_started {
        state.service.clear_update_notice();
        state.adapter.answer_native_update(true);
        return Ok(());
    }
    let operation = crate::UpdateOperation::begin().ok_or("Update is already in progress")?;
    let status = state.service.get_update_status();
    if status.state == UpdateState::ReadyToInstall {
        let verified = crate::VERIFIED_UPDATE.lock().unwrap().clone();
        let adapter = state.adapter.clone();
        let service = state.service.clone();
        let result = tokio::task::spawn_blocking(move || {
            let _operation = operation;
            let result = (|| {
                let update = verified.ok_or("Update must be downloaded again")?;
                if status.downloaded_path.as_deref() != update.path().to_str() {
                    return Err("Update must be downloaded again".into());
                }
                let (_verified_handle, path) = update.open_for_install(&adapter.app_data_dir().join("updates"))?;
                adapter.install_update_file(&path)
            })();
            if let Err(error) = &result {
                *crate::VERIFIED_UPDATE.lock().unwrap() = None;
                service.set_update_status(UpdateStatusInfo {
                    state: UpdateState::Error,
                    downloaded_path: None,
                    error: Some(error.clone()),
                    ..status
                });
            }
            result
        }).await.map_err(|error| error.to_string())?;
        if result? { app.exit(0); }
        return Ok(());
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
pub fn acknowledge_popup(window: tauri::WebviewWindow, state: State<'_, SharedAppState>, expected: Option<dearping_core::domain::NotificationRef>) -> Result<ClientSnapshot, String> {
    state.service.acknowledge_popup_for(expected).map(|snapshot| ClientSnapshot::for_window(snapshot, &window))
}

#[tauri::command]
pub fn snooze_popup(
    window: tauri::WebviewWindow,
    state: State<'_, SharedAppState>,
    minutes: Option<i64>,
    expected: Option<dearping_core::domain::NotificationRef>,
) -> Result<ClientSnapshot, String> {
    state.service.snooze_popup_for(minutes, expected).map(|snapshot| ClientSnapshot::for_window(snapshot, &window))
}

#[tauri::command]
pub fn reply_popup(
    window: tauri::WebviewWindow,
    state: State<'_, SharedAppState>,
    content: String,
    expected: Option<dearping_core::domain::NotificationRef>,
) -> Result<ClientSnapshot, String> {
    state.service.reply_popup_for(content, expected).map(|snapshot| ClientSnapshot::for_window(snapshot, &window))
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

    #[test]
    fn state_events_keep_pairing_status_without_exposing_credentials() {
        let (service, _) = fixture(false);
        let mut snapshot = service.get_snapshot();
        snapshot.sync_settings.username = Some("broker-account".into());
        snapshot.sync_settings.password = Some("broker-password".into());
        snapshot.contacts[1].pairing_secret = "contact-key".into();
        let serialized = serde_json::to_value(ClientSnapshot::redacted(snapshot)).unwrap();
        assert_eq!(serialized["paired_contact_ids"], serde_json::json!(["partner-default"]));
        assert_eq!(serialized["contacts"][1]["pairing_secret"], "");
        assert!(serialized["sync_settings"]["username"].is_null());
        assert!(serialized["sync_settings"]["password"].is_null());
    }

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
        shortcuts: Mutex<Vec<Option<String>>>,
        fail_shortcut: AtomicBool,
    }

    impl TestAdapter {
        fn new(enabled: bool, fail_on_call: Option<usize>) -> Self {
            Self {
                enabled: AtomicBool::new(enabled),
                calls: Mutex::new(Vec::new()),
                fail_on_call,
                shortcuts: Mutex::new(Vec::new()),
                fail_shortcut: AtomicBool::new(false),
            }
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
        fn supports_global_shortcut(&self) -> bool { true }
        fn set_quick_send_shortcut(&self, shortcut: Option<&dearping_core::shortcut::ParsedShortcut>) -> Result<(), String> {
            let canonical = shortcut.map(|s| s.canonical_string());
            self.shortcuts.lock().unwrap().push(canonical);
            if self.fail_shortcut.load(Ordering::SeqCst) {
                return Err("shortcut_registration_failed".into());
            }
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

    #[test]
    fn shortcut_restore_reports_registration_failure_and_can_retry() {
        let (service, store) = fixture(false);
        let adapter = TestAdapter::new(false, None);
        let saved_shortcut = store.saved.lock().unwrap().preferences.quick_send_shortcut.clone();
        let initial_writes = store.writes.load(Ordering::SeqCst);

        adapter.fail_shortcut.store(true, Ordering::SeqCst);
        assert_eq!(restore_quick_send_shortcut(&service, &adapter).unwrap_err(), "shortcut_registration_failed");
        assert_eq!(service.get_snapshot().preferences.quick_send_shortcut, saved_shortcut);

        adapter.fail_shortcut.store(false, Ordering::SeqCst);
        restore_quick_send_shortcut(&service, &adapter).unwrap();
        assert_eq!(*adapter.shortcuts.lock().unwrap(), vec![Some(saved_shortcut.clone()), Some(saved_shortcut)]);
        assert_eq!(store.writes.load(Ordering::SeqCst), initial_writes);
    }

    #[test]
    fn shortcut_transaction_validates_registers_and_rolls_back_on_save_failure() {
        let (service, store) = fixture(false);
        let adapter = TestAdapter::new(false, None);

        // 1. OS conflict does not mutate persisted preferences.
        adapter.fail_shortcut.store(true, Ordering::SeqCst);
        let err = patch_preferences_transaction(
            &service,
            &adapter,
            PreferencesPatch { quick_send_shortcut: Some("Cmd+Shift+R".into()), ..Default::default() },
        ).unwrap_err();
        assert_eq!(err, "shortcut_registration_failed");
        assert_eq!(service.get_snapshot().preferences.quick_send_shortcut, "Control+Shift+Space");

        // 2. Successful registration normalizes and saves.
        adapter.fail_shortcut.store(false, Ordering::SeqCst);
        let (_, snap) = patch_preferences_transaction(
            &service,
            &adapter,
            PreferencesPatch { quick_send_shortcut: Some("Cmd+Shift+R".into()), ..Default::default() },
        ).unwrap();
        assert_eq!(snap.preferences.quick_send_shortcut, "Shift+Meta+R");
        assert_eq!(store.saved.lock().unwrap().preferences.quick_send_shortcut, "Shift+Meta+R");

        // 3. Storage failure rolls the OS hotkey back to the previous shortcut.
        adapter.shortcuts.lock().unwrap().clear();
        store.fail.store(true, Ordering::SeqCst);
        assert!(patch_preferences_transaction(
            &service,
            &adapter,
            PreferencesPatch { quick_send_shortcut: Some("Control+Alt+K".into()), ..Default::default() },
        ).is_err());
        assert_eq!(
            *adapter.shortcuts.lock().unwrap(),
            vec![Some("Control+Alt+K".to_string()), Some("Shift+Meta+R".to_string())]
        );
        assert_eq!(service.get_snapshot().preferences.quick_send_shortcut, "Shift+Meta+R");
    }
}
