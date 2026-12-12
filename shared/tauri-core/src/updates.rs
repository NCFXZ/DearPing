use dearping_core::domain::{NotificationRef, UpdateReminder, UpdateState, UpdateStatusInfo};
use dearping_core::platform::{NativeUpdateEvent, PlatformAdapter};
use dearping_core::service::{DearPingService, UpdateNoticeKind};
use dearping_core::updater::{
    check_github_latest_release, download_verified_release_asset, is_trusted_release_page,
    VerifiedUpdate, GITHUB_RELEASES_PAGE,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

static UPDATE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static VERIFIED_UPDATE: Mutex<Option<VerifiedUpdate>> = Mutex::new(None);

struct UpdateOperation<'a> {
    gate: &'a AtomicBool,
    installer_started: bool,
}

impl<'a> UpdateOperation<'a> {
    fn begin(gate: &'a AtomicBool) -> Option<Self> {
        gate
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()?;
        Some(Self {
            gate,
            installer_started: false,
        })
    }

    fn keep_until_exit(mut self) {
        self.installer_started = true;
    }
}

impl Drop for UpdateOperation<'_> {
    fn drop(&mut self) {
        if !self.installer_started {
            self.gate.store(false, Ordering::SeqCst);
        }
    }
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

fn finish_reminder(service: &DearPingService, reminder: &UpdateReminder) {
    if let Err(error) = service.finish_update_reminder(reminder) {
        tracing::warn!(%error, "Failed to clear the offered update reminder");
    }
}

pub(crate) fn start_native_update_reminders(service: Arc<DearPingService>, adapter: Arc<dyn PlatformAdapter>) {
    tauri::async_runtime::spawn(async move {
        loop {
            if service.needs_native_update_reoffer(now_ms()) {
                adapter.remind_native_update();
            }
            // A background check can fail immediately while offline. Space out
            // retries and re-read the wall clock after sleep or a clock change.
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

pub(crate) fn start_release_checks(service: Arc<DearPingService>, adapter: Arc<dyn PlatformAdapter>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        spawn_release_check(service.clone(), adapter.clone(), false);
        loop {
            // Keep the on-disk reminder on failed or busy checks without
            // repeatedly hitting GitHub in the two-second reminder scheduler.
            tokio::time::sleep(Duration::from_secs(60)).await;
            if service.needs_native_update_reoffer(now_ms()) {
                spawn_release_check(service.clone(), adapter.clone(), false);
            }
        }
    });
}

pub(crate) fn spawn_release_check(
    service: Arc<DearPingService>,
    adapter: Arc<dyn PlatformAdapter>,
    user_initiated: bool,
) {
    let Some(operation) = UpdateOperation::begin(&UPDATE_IN_FLIGHT) else { return; };
    let reminder = service.due_update_reminder(now_ms());
    let status = service.get_update_status();
    if status.downloaded_path.is_some()
        && (user_initiated || reminder.as_ref().is_some_and(|due| {
            Some(due.version.as_str()) == status.latest_version.as_deref()
        }))
        && VERIFIED_UPDATE.lock().unwrap().is_some()
    {
        offer_release_update(&service, status, UpdateNoticeKind::Ready, user_initiated);
        return;
    }
    service.set_update_status(UpdateStatusInfo {
        state: UpdateState::Checking,
        error: None,
        ..status.clone()
    });
    tauri::async_runtime::spawn(async move {
        let _operation = operation;
        check_release(&service, &*adapter, status, user_initiated, reminder).await;
    });
}

async fn check_release(
    service: &DearPingService,
    adapter: &dyn PlatformAdapter,
    previous: UpdateStatusInfo,
    user_initiated: bool,
    reminder: Option<UpdateReminder>,
) {
    let current_version = previous.current_version;
    let checked = check_github_latest_release(&current_version, adapter.platform_name()).await;
    let mut status = UpdateStatusInfo {
        last_checked_ms: Some(now_ms()),
        ..UpdateStatusInfo::idle(current_version)
    };
    let mut info = match checked {
        Ok(info) => info,
        Err(error) => {
            update_failed(service, "update_check_failed", &error, status);
            return;
        }
    };
    status.latest_version = Some(info.latest_version.clone());
    status.release_url = Some(std::mem::take(&mut info.release_url));
    if !info.has_update {
        *VERIFIED_UPDATE.lock().unwrap() = None;
        service.clear_update_notice();
        service.set_update_status(UpdateStatusInfo { state: UpdateState::UpToDate, ..status });
        if let Some(reminder) = reminder {
            finish_reminder(service, &reminder);
        }
        return;
    }
    // Queued and visible offers only live in memory. Keep the deadline on
    // disk until resolve_update_notice records the user's answer.
    status.release_notes = info.release_notes.take();
    if info.asset_name.as_deref().is_some_and(|name| adapter.can_install_update_asset(name)) {
        status.asset_name.clone_from(&info.asset_name);
        status.asset_download_url.clone_from(&info.asset_download_url);
        status.total_bytes = info.asset_size;
        let directory = adapter.app_data_dir().join("updates");
        let cached = tokio::task::spawn_blocking(move || info.cached_update(&directory))
            .await
            .ok()
            .flatten();
        if let Some(update) = cached {
            offer_downloaded_update(service, status, update, user_initiated);
            return;
        }
    }
    *VERIFIED_UPDATE.lock().unwrap() = None;
    if status.asset_download_url.is_some() && service.get_snapshot().preferences.auto_download_updates {
        download_release(service, adapter, status, user_initiated).await;
    } else {
        offer_release_update(service, status, UpdateNoticeKind::Available, user_initiated);
    }
}

fn offer_release_update(
    service: &DearPingService,
    mut status: UpdateStatusInfo,
    kind: UpdateNoticeKind,
    user_initiated: bool,
) -> bool {
    let Some(version) = status.latest_version.clone() else { return false; };
    status.state = match kind {
        UpdateNoticeKind::Available => UpdateState::Available,
        UpdateNoticeKind::Ready => UpdateState::ReadyToInstall,
    };
    service.set_update_status(status.clone());
    let accepted = service.show_update_notice(kind, &version, !user_initiated);
    if !accepted {
        service.clear_update_notice();
        // The existing Settings button becomes Check for Updates while an
        // offer is deferred. The verified installer remains available.
        service.set_update_status(UpdateStatusInfo { state: UpdateState::Idle, ..status });
    }
    accepted
}

fn offer_downloaded_update(
    service: &DearPingService,
    mut status: UpdateStatusInfo,
    update: VerifiedUpdate,
    user_initiated: bool,
) {
    status.downloaded_path = Some(update.path().to_string_lossy().into_owned());
    status.downloaded_bytes = status.total_bytes.unwrap_or(status.downloaded_bytes);
    *VERIFIED_UPDATE.lock().unwrap() = Some(update);
    offer_release_update(service, status, UpdateNoticeKind::Ready, user_initiated);
}

fn update_failed(service: &DearPingService, message: &str, error: &str, status: UpdateStatusInfo) {
    tracing::warn!(%error, failure = message, "Release updater failed");
    service.clear_update_notice();
    service.set_update_status(UpdateStatusInfo {
        state: UpdateState::Error,
        downloaded_path: None,
        error: Some(message.into()),
        ..status
    });
}

pub(crate) fn spawn_release_download(
    service: Arc<DearPingService>,
    adapter: Arc<dyn PlatformAdapter>,
    user_initiated: bool,
) {
    let Some(operation) = UpdateOperation::begin(&UPDATE_IN_FLIGHT) else { return; };
    let status = service.get_update_status();
    if status.downloaded_path.is_some() || status.asset_download_url.is_none() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let _operation = operation;
        download_release(&service, &*adapter, status, user_initiated).await;
    });
}

async fn download_release(
    service: &DearPingService,
    adapter: &dyn PlatformAdapter,
    status: UpdateStatusInfo,
    user_initiated: bool,
) {
    let (Some(url), Some(name)) = (status.asset_download_url.as_deref(), status.asset_name.as_deref()) else {
        return;
    };
    if !adapter.can_install_update_asset(name) { return; }
    let destination = adapter.app_data_dir().join("updates");
    *VERIFIED_UPDATE.lock().unwrap() = None;
    service.clear_update_notice();
    let progress = |downloaded_bytes, total_bytes: Option<u64>| {
        service.set_update_status(UpdateStatusInfo {
            state: UpdateState::Downloading,
            error: None,
            downloaded_bytes,
            total_bytes: total_bytes.or(status.total_bytes),
            ..status.clone()
        });
    };
    progress(0, status.total_bytes);
    match download_verified_release_asset(url, &destination, name, &status.current_version, progress).await {
        Ok(update) => offer_downloaded_update(service, service.get_update_status(), update, user_initiated),
        Err(error) => update_failed(service, "update_download_failed", &error, service.get_update_status()),
    }
}

pub(crate) async fn resolve_release_notice(
    service: Arc<DearPingService>,
    adapter: Arc<dyn PlatformAdapter>,
    expected: &NotificationRef,
    remind_days: Option<u32>,
) -> Result<bool, String> {
    // Serialize both accepting the occurrence and starting its operation with
    // checks and download completions. A stale click cannot use a newer asset.
    let Some(operation) = UpdateOperation::begin(&UPDATE_IN_FLIGHT) else { return Ok(false); };
    let Some((kind, status)) = resolve_current_release_notice(&service, expected, remind_days)? else {
        return Ok(false);
    };
    match kind {
        UpdateNoticeKind::Available if status.asset_download_url.is_some() => {
            tauri::async_runtime::spawn(async move {
                let _operation = operation;
                download_release(&service, &*adapter, status, true).await;
            });
            Ok(false)
        }
        _ => install_or_open(service, adapter, status, operation).await,
    }
}

fn resolve_current_release_notice(
    service: &DearPingService,
    expected: &NotificationRef,
    remind_days: Option<u32>,
) -> Result<Option<(UpdateNoticeKind, UpdateStatusInfo)>, String> {
    let Some((kind, version)) = service.resolve_update_notice(expected, remind_days)? else {
        return Ok(None);
    };
    let status = service.get_update_status();
    let still_current = status.latest_version.as_deref() == Some(version.as_str())
        && matches!((status.state, kind),
            (UpdateState::Available, UpdateNoticeKind::Available)
                | (UpdateState::ReadyToInstall, UpdateNoticeKind::Ready));
    if !still_current {
        return Ok(None);
    }
    if remind_days.is_some() {
        service.set_update_status(UpdateStatusInfo { state: UpdateState::Idle, ..status });
        return Ok(None);
    }
    Ok(Some((kind, status)))
}

pub(crate) async fn install_release(
    service: Arc<DearPingService>,
    adapter: Arc<dyn PlatformAdapter>,
) -> Result<bool, String> {
    let operation = UpdateOperation::begin(&UPDATE_IN_FLIGHT).ok_or("update_in_progress")?;
    let status = service.get_update_status();
    install_or_open(service, adapter, status, operation).await
}

async fn install_or_open(
    service: Arc<DearPingService>,
    adapter: Arc<dyn PlatformAdapter>,
    status: UpdateStatusInfo,
    operation: UpdateOperation<'static>,
) -> Result<bool, String> {
    service.clear_update_notice();
    if status.state != UpdateState::ReadyToInstall {
        let url = status.release_url.as_deref().unwrap_or(GITHUB_RELEASES_PAGE);
        if !is_trusted_release_page(url) { return Err("Untrusted release page".into()); }
        return adapter.open_external_url(url).map(|()| false);
    }
    tokio::task::spawn_blocking(move || {
        let verified = VERIFIED_UPDATE.lock().unwrap().clone();
        let result = (|| {
            let update = verified.ok_or("Update must be downloaded again")?;
            if status.downloaded_path.as_deref() != update.path().to_str() {
                return Err("Update must be downloaded again".into());
            }
            let (_file, path) = update.open_for_install(&adapter.app_data_dir().join("updates"))?;
            adapter.install_update_file(&path)
        })();
        match result {
            Ok(should_exit) => {
                // Keep subsequent clicks and checks out while the native installer waits for shutdown.
                if should_exit {
                    operation.keep_until_exit();
                }
                Ok(should_exit)
            }
            Err(error) => {
                *VERIFIED_UPDATE.lock().unwrap() = None;
                update_failed(&service, "update_install_failed", &error, status);
                Err("update_install_failed".into())
            }
        }
    }).await.map_err(|error| error.to_string())?
}

/// Mirrors a platform updater into the shared status and the island.
/// Returns false only when a `Found` / `ReadyToInstall` offer should be put away
/// unseen because the user asked to hear about that version later.
pub(crate) fn handle_native_update_event(service: &DearPingService, event: NativeUpdateEvent) -> bool {
    let status = service.get_update_status();
    let now_ms = now_ms();
    let with_state = |state: UpdateState| UpdateStatusInfo { state, error: None, ..status.clone() };
    match event {
        NativeUpdateEvent::Checking => {
            service.set_update_status(with_state(UpdateState::Checking));
        }
        NativeUpdateEvent::UpToDate => {
            if let Some(reminder) = service.due_update_reminder(now_ms) {
                finish_reminder(service, &reminder);
            }
            service.set_update_status(UpdateStatusInfo {
                latest_version: None,
                downloaded_bytes: 0,
                total_bytes: None,
                last_checked_ms: Some(now_ms),
                ..with_state(UpdateState::UpToDate)
            });
        }
        NativeUpdateEvent::Failed(error) => {
            service.clear_update_notice();
            service.set_update_status(UpdateStatusInfo {
                state: UpdateState::Error,
                error: Some(error),
                last_checked_ms: Some(now_ms),
                ..status
            });
        }
        NativeUpdateEvent::Found { version, downloaded, user_initiated } => {
            let (state, kind) = if downloaded {
                (UpdateState::ReadyToInstall, UpdateNoticeKind::Ready)
            } else {
                (UpdateState::Available, UpdateNoticeKind::Available)
            };
            service.set_update_status(UpdateStatusInfo {
                latest_version: Some(version.clone()),
                downloaded_bytes: 0,
                total_bytes: None,
                last_checked_ms: Some(now_ms),
                ..with_state(state)
            });
            // A check the user started always answers in the island.
            return service.show_update_notice(kind, &version, !user_initiated);
        }
        NativeUpdateEvent::Downloading { received, expected } => {
            service.set_update_status(UpdateStatusInfo {
                downloaded_bytes: received,
                total_bytes: expected.or(status.total_bytes),
                ..with_state(UpdateState::Downloading)
            });
        }
        NativeUpdateEvent::Extracting => {
            service.set_update_status(UpdateStatusInfo {
                downloaded_bytes: status.total_bytes.unwrap_or(status.downloaded_bytes),
                ..with_state(UpdateState::Downloading)
            });
        }
        NativeUpdateEvent::ReadyToInstall { version, user_initiated } => {
            service.set_update_status(UpdateStatusInfo {
                latest_version: Some(version.clone()),
                ..with_state(UpdateState::ReadyToInstall)
            });
            // After the user's own download, show it even if an older reminder exists.
            return service.show_update_notice(UpdateNoticeKind::Ready, &version, !user_initiated);
        }
        NativeUpdateEvent::Installing => service.clear_update_notice(),
        NativeUpdateEvent::Ended => {
            service.clear_update_notice();
            let state = match status.state {
                UpdateState::Checking => Some(UpdateState::Idle),
                // A cancelled download can be offered again from settings.
                UpdateState::Downloading => Some(UpdateState::Available),
                _ => None,
            };
            if let Some(state) = state { service.set_update_status(with_state(state)); }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use dearping_core::domain::{PersistedState, PopupSourceKind, UpdateReminder};
    use dearping_core::storage::{JsonFileStore, StateStore};
    use dearping_core::sync::NoopSyncTransport;
    use std::sync::Arc;

    #[test]
    fn installer_launch_keeps_update_gate_held_through_exit() {
        let gate = AtomicBool::new(false);
        let check = UpdateOperation::begin(&gate).unwrap();
        assert!(UpdateOperation::begin(&gate).is_none());
        drop(check);

        let install = UpdateOperation::begin(&gate).unwrap();
        install.keep_until_exit();
        assert!(UpdateOperation::begin(&gate).is_none());
    }

    #[test]
    fn native_reminder_survives_failure_and_restart_until_answer_or_no_update() {
        let directory = std::env::temp_dir().join(format!("dearping-update-reminder-{}-{}", std::process::id(), now_ms()));
        let store = Arc::new(JsonFileStore::new(directory.join("state.json")));
        let mut state = PersistedState::new_default();
        state.update_reminder = Some(UpdateReminder { version: "1.3.0".into(), remind_at_ms: 1_000 });
        store.save(&state).unwrap();
        let open = || DearPingService::new(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
        let service = open();
        assert!(!service.needs_native_update_reoffer(999));
        assert!(service.needs_native_update_reoffer(1_000));
        handle_native_update_event(&service, NativeUpdateEvent::Checking);
        handle_native_update_event(&service, NativeUpdateEvent::Failed("offline".into()));
        handle_native_update_event(&service, NativeUpdateEvent::Ended);
        assert_eq!(store.load().unwrap().update_reminder, state.update_reminder);
        drop(service);

        let service = open();
        assert!(service.needs_native_update_reoffer(1_001));
        service.set_runtime_suppressed(true);
        let ready = || NativeUpdateEvent::ReadyToInstall { version: "1.3.0".into(), user_initiated: false };
        assert!(handle_native_update_event(&service, ready()));
        assert!(service.get_active_popup().is_none());
        assert!(!service.needs_native_update_reoffer(1_001));
        assert_eq!(store.load().unwrap().update_reminder, state.update_reminder);
        service.set_runtime_suppressed(false);
        let notice = service.get_active_popup().unwrap();
        assert_eq!(notice.source_kind, PopupSourceKind::UpdateReady);
        assert!(!service.needs_native_update_reoffer(1_001));
        let expected = NotificationRef { id: notice.id, occurrence_key: notice.occurrence_key };
        service.resolve_update_notice(&expected, Some(3)).unwrap().unwrap();
        handle_native_update_event(&service, NativeUpdateEvent::UpToDate);
        let rescheduled = store.load().unwrap().update_reminder.unwrap();
        assert!(rescheduled.remind_at_ms > now_ms());
        // A successful later check with no eligible release retires a due reminder.
        drop(service);
        store.save(&state).unwrap();
        let service = open();
        handle_native_update_event(&service, NativeUpdateEvent::UpToDate);
        assert!(store.load().unwrap().update_reminder.is_none());
        assert!(!service.needs_native_update_reoffer(1_002));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn release_reminder_survives_a_queued_offer_and_an_offline_restart() {
        let directory = std::env::temp_dir().join(format!("dearping-release-retry-{}-{}", std::process::id(), now_ms()));
        let store = Arc::new(JsonFileStore::new(directory.join("state.json")));
        let mut state = PersistedState::new_default();
        state.update_reminder = Some(UpdateReminder { version: "1.3.0".into(), remind_at_ms: 1_000 });
        store.save(&state).unwrap();
        let open = || DearPingService::new(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
        let status = UpdateStatusInfo {
            latest_version: Some("1.3.0".into()),
            ..UpdateStatusInfo::idle("1.2.2")
        };
        let service = open();
        service.set_runtime_suppressed(true);
        assert!(offer_release_update(&service, status.clone(), UpdateNoticeKind::Available, false));
        assert!(service.get_active_popup().is_none());
        assert!(!service.needs_native_update_reoffer(now_ms()));
        assert_eq!(store.load().unwrap().update_reminder, state.update_reminder);
        drop(service);

        let service = open();
        update_failed(&service, "update_check_failed", "offline", status.clone());
        assert!(service.needs_native_update_reoffer(now_ms()));
        assert!(offer_release_update(&service, status, UpdateNoticeKind::Ready, false));
        assert!(!service.needs_native_update_reoffer(now_ms()));
        assert_eq!(store.load().unwrap().update_reminder, state.update_reminder);
        let notice = service.get_active_popup().unwrap();
        let expected = NotificationRef { id: notice.id, occurrence_key: notice.occurrence_key };
        resolve_current_release_notice(&service, &expected, Some(3)).unwrap();
        assert!(store.load().unwrap().update_reminder.unwrap().remind_at_ms > now_ms());
        assert!(!service.needs_native_update_reoffer(now_ms()));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_deferred_installer_stays_staged_and_only_the_new_offer_can_install_it() {
        let directory = std::env::temp_dir().join(format!("dearping-release-offer-{}", std::process::id()));
        let store = Arc::new(JsonFileStore::new(directory.join("state.json")));
        let service = DearPingService::new(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
        let status = UpdateStatusInfo {
            latest_version: Some("1.3.0".into()),
            downloaded_path: Some("DearPing_1.3.0_x64-setup.exe".into()),
            ..UpdateStatusInfo::idle("1.2.1")
        };
        let current_ref = || {
            let notice = service.get_active_popup().unwrap();
            NotificationRef { id: notice.id, occurrence_key: notice.occurrence_key }
        };
        assert!(offer_release_update(&service, status.clone(), UpdateNoticeKind::Ready, false));
        let old = current_ref();
        assert!(resolve_current_release_notice(&service, &old, Some(3)).unwrap().is_none());
        assert!(service.get_active_popup().is_none());
        let deferred = service.get_update_status();
        assert_eq!(deferred.state, UpdateState::Idle);
        assert_eq!(deferred.downloaded_path, status.downloaded_path);
        assert_eq!(store.load().unwrap().update_reminder.unwrap().version, "1.3.0");
        assert!(!offer_release_update(&service, deferred.clone(), UpdateNoticeKind::Ready, false));

        assert!(offer_release_update(&service, deferred, UpdateNoticeKind::Ready, true));
        let current = current_ref();
        assert_eq!(old.id, current.id);
        assert_ne!(old.occurrence_key, current.occurrence_key);
        assert!(resolve_current_release_notice(&service, &old, None).unwrap().is_none());
        assert_eq!(current_ref().occurrence_key, current.occurrence_key);
        let (kind, answer) = resolve_current_release_notice(&service, &current, None).unwrap().unwrap();
        assert_eq!(kind, UpdateNoticeKind::Ready);
        assert_eq!(answer.downloaded_path, status.downloaded_path);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn native_events_drive_status_and_island() {
        let directory = std::env::temp_dir().join(format!("dearping-native-update-{}-{}", std::process::id(), now_ms()));
        let store = Arc::new(JsonFileStore::new(directory.join("state.json")));
        let service = DearPingService::new(store, Arc::new(NoopSyncTransport)).unwrap();

        assert!(handle_native_update_event(&service, NativeUpdateEvent::Checking));
        assert_eq!(service.get_update_status().state, UpdateState::Checking);
        assert!(handle_native_update_event(&service, NativeUpdateEvent::Found {
            version: "1.3.0".into(), downloaded: false, user_initiated: false,
        }));
        let status = service.get_update_status();
        assert_eq!((status.state, status.latest_version.as_deref()), (UpdateState::Available, Some("1.3.0")));
        let notice = service.get_active_popup().unwrap();
        assert_eq!(notice.source_kind, PopupSourceKind::UpdateAvailable);

        // Remind in a day: the next scheduled offer of 1.3.0 stays hidden.
        let expected = dearping_core::domain::NotificationRef { id: notice.id, occurrence_key: notice.occurrence_key };
        assert!(service.resolve_update_notice(&expected, Some(1)).unwrap().is_some());
        assert!(!handle_native_update_event(&service, NativeUpdateEvent::Found {
            version: "1.3.0".into(), downloaded: true, user_initiated: false,
        }));
        assert!(service.get_active_popup().is_none());

        // Downloading then ready after the user's own choice.
        handle_native_update_event(&service, NativeUpdateEvent::Downloading { received: 10, expected: Some(40) });
        let status = service.get_update_status();
        assert_eq!((status.state, status.downloaded_bytes, status.total_bytes), (UpdateState::Downloading, 10, Some(40)));
        handle_native_update_event(&service, NativeUpdateEvent::Extracting);
        assert_eq!(service.get_update_status().downloaded_bytes, 40);
        assert!(handle_native_update_event(&service, NativeUpdateEvent::ReadyToInstall {
            version: "1.3.0".into(), user_initiated: true,
        }));
        assert_eq!(service.get_active_popup().unwrap().source_kind, PopupSourceKind::UpdateReady);
        assert_eq!(service.get_update_status().state, UpdateState::ReadyToInstall);

        handle_native_update_event(&service, NativeUpdateEvent::Installing);
        assert!(service.get_active_popup().is_none());
        handle_native_update_event(&service, NativeUpdateEvent::Failed("signature".into()));
        assert_eq!(service.get_update_status().error.as_deref(), Some("signature"));
        let _ = std::fs::remove_dir_all(directory);
    }
}
