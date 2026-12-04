use dearping_core::domain::{UpdateState, UpdateStatusInfo};
use dearping_core::platform::NativeUpdateEvent;
use dearping_core::service::{DearPingService, UpdateNoticeKind};

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

pub(crate) fn retry_due_update_reminder(service: &DearPingService, now_ms: i64, remind: impl FnOnce() -> bool) {
    let Some(reminder) = service.due_update_reminder(now_ms) else { return; };
    if remind() {
        if let Err(error) = service.finish_update_reminder(&reminder) {
            tracing::warn!(%error, "Failed to clear the offered update reminder");
        }
    }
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
    fn a_busy_native_session_keeps_the_due_reminder_until_it_can_reoffer() {
        let directory = std::env::temp_dir().join(format!("dearping-update-reminder-{}-{}", std::process::id(), now_ms()));
        let store = Arc::new(JsonFileStore::new(directory.join("state.json")));
        let mut state = PersistedState::new_default();
        state.update_reminder = Some(UpdateReminder { version: "1.3.0".into(), remind_at_ms: 1_000 });
        store.save(&state).unwrap();
        let service = DearPingService::new(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
        retry_due_update_reminder(&service, 999, || panic!("the reminder is not due"));
        retry_due_update_reminder(&service, 1_000, || false);
        assert_eq!(store.load().unwrap().update_reminder, state.update_reminder);
        retry_due_update_reminder(&service, 1_001, || true);
        assert!(store.load().unwrap().update_reminder.is_none());
        retry_due_update_reminder(&service, 1_002, || panic!("the reminder was already offered"));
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
