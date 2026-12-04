use super::*;
use crate::domain::{NotificationRef, SyncConnectionState, UpdateState};
use crate::platform::PopupPrivacyState;
use crate::storage::JsonFileStore;
use crate::sync::NoopSyncTransport;
use std::path::PathBuf;

struct RuntimeFixture {
    service: DearPingService,
    store: Arc<JsonFileStore>,
    directory: PathBuf,
}

impl RuntimeFixture {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!("dearping-runtime-{}", uuid::Uuid::new_v4()));
        let store = Arc::new(JsonFileStore::new(directory.join("state.json")));
        let service = DearPingService::new(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
        Self { service, store, directory }
    }

    fn ping(&self, content: &str) {
        self.service.send_instant_ping(SendInstantPingInput {
            content: content.into(), target_contact_id: "self".into(), ..Default::default()
        }).unwrap();
    }
}

impl Drop for RuntimeFixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.directory); }
}

fn notification_ref(popup: &PopupPayload) -> NotificationRef {
    NotificationRef { id: popup.id.clone(), occurrence_key: popup.occurrence_key.clone() }
}

#[test]
fn reconnects_without_other_devices_or_contacts_keep_the_local_notification_visible() {
    for own_group in [false, true] {
        let fixture = RuntimeFixture::new();
        let service = &fixture.service;
        if own_group { service.create_my_device_code("Only computer".into()).unwrap(); }
        fixture.ping("Keep me visible while offline");
        let id = service.get_active_popup().unwrap().id;
        let mut events = service.subscribe();
        for _ in 0..3 {
            service.handle_sync_inbound(SyncInbound::ContactSyncStarted);
            if own_group { service.handle_sync_inbound(SyncInbound::DeviceSyncStarted); }
            let status = SyncStatusInfo { state: SyncConnectionState::Error, ..Default::default() };
            service.handle_sync_inbound(SyncInbound::StatusChanged(status));
            service.tick_scheduler();
            assert_eq!(service.get_active_popup().unwrap().id, id);
        }
        let saved = fixture.store.load().unwrap();
        assert_eq!(saved.open_notification.unwrap().id, id);
        assert!(saved.pending_popups.is_empty());
        while let Ok(event) = events.try_recv() {
            assert!(!matches!(event, ServiceEvent::PopupDismissed | ServiceEvent::PopupTriggered(_)));
        }
    }
}

#[test]
fn compact_handoff_is_opt_in_chooses_the_latest_arrival_and_never_rotates_old_unread_items() {
    let fixture = RuntimeFixture::new();
    let service = &fixture.service;
    fixture.ping("A stays visible until the compact host opts in");
    let a = service.get_active_popup().unwrap();
    fixture.ping("B stays in the older unread queue");
    let b = service.inner.lock().unwrap().persisted.pending_popups[0].id.clone();
    fixture.ping("C is the newest arrival");
    let c = service.inner.lock().unwrap().persisted.pending_popups[1].id.clone();
    assert_eq!(service.get_active_popup().unwrap().id, a.id);
    let mut events = service.subscribe();
    assert!(service.present_next_pending_popup(notification_ref(&a)).unwrap());
    let current = service.get_active_popup().unwrap();
    assert_eq!(current.id, c);
    let persisted = fixture.store.load().unwrap();
    assert_eq!(persisted.pending_popups.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), vec![b.as_str(), a.id.as_str()]);
    assert_eq!(persisted.open_notification.unwrap().id, c);
    assert!(service.get_snapshot().instant_pings.iter().all(|p| p.acknowledged_at_ms.is_none() && p.snoozed_until_ms.is_none()));
    while events.try_recv().is_ok() {}
    assert!(!service.present_next_pending_popup(notification_ref(&current)).unwrap());
    assert!(events.try_recv().is_err(), "no fresh arrival must produce no event loop");
    service.acknowledge_popup().unwrap();
    let current = service.get_active_popup().unwrap();
    assert_eq!(current.id, b);
    assert!(!service.present_next_pending_popup(notification_ref(&current)).unwrap());
    service.acknowledge_popup().unwrap();
    assert_eq!(service.get_active_popup().unwrap().id, a.id);
}

#[test]
fn compact_handoff_rejects_stale_buttons_suppression_and_previews_without_consuming_the_arrival() {
    let fixture = RuntimeFixture::new();
    let service = &fixture.service;
    fixture.ping("A"); let a = service.get_active_popup().unwrap(); fixture.ping("B");
    assert!(!service.present_next_pending_popup(NotificationRef { id: "stale".into(), occurrence_key: None }).unwrap());
    service.set_runtime_suppressed(true);
    assert!(!service.present_next_pending_popup(notification_ref(&a)).unwrap());
    service.set_runtime_suppressed(false);
    service.patch_preferences(PreferencesPatch { dnd_enabled: Some(true), ..Default::default() }).unwrap();
    assert!(!service.present_next_pending_popup(notification_ref(&a)).unwrap());
    service.patch_preferences(PreferencesPatch { dnd_enabled: Some(false), ..Default::default() }).unwrap();
    let preview = service.trigger_preview_popup(None);
    assert!(!service.present_next_pending_popup(notification_ref(&preview)).unwrap());
    service.acknowledge_popup().unwrap();
    assert_eq!(service.get_active_popup().unwrap().id, a.id);
    assert!(service.present_next_pending_popup(notification_ref(&a)).unwrap());
    let b = service.get_active_popup().unwrap();
    service.set_runtime_suppressed(true); service.requeue_active_popup(); service.set_runtime_suppressed(false);
    assert_eq!(service.get_active_popup().unwrap().id, b.id);
    assert!(!service.present_next_pending_popup(notification_ref(&b)).unwrap(), "a privacy restore is not a new arrival");
}

#[test]
fn compact_handoff_distinguishes_daily_occurrences_and_ignores_duplicate_enqueues() {
    let fixture = RuntimeFixture::new(); let service = &fixture.service;
    fixture.ping("seed");
    let first = {
        let mut inner = service.inner.lock().unwrap();
        let mut first = inner.active_popup.take().unwrap();
        first.source_kind = PopupSourceKind::ScheduledReminder; first.occurrence_key = Some("2030-01-01 09:00".into());
        let mut next = first.clone(); next.occurrence_key = Some("2030-01-01 10:00".into());
        inner.active_popup = Some(first.clone()); enqueue_popup(&mut inner, next.clone()); enqueue_popup(&mut inner, next);
        assert_eq!(inner.persisted.pending_popups.len(), 1);
        first
    };
    assert!(!service.present_next_pending_popup(NotificationRef { id: first.id.clone(), occurrence_key: Some("wrong-slot".into()) }).unwrap());
    assert!(service.present_next_pending_popup(notification_ref(&first)).unwrap());
    let next = service.get_active_popup().unwrap();
    assert_eq!(next.occurrence_key.as_deref(), Some("2030-01-01 10:00"));
    assert!(!service.present_next_pending_popup(notification_ref(&next)).unwrap());
    assert_eq!(fixture.store.load().unwrap().pending_popups[0].occurrence_key, first.occurrence_key);
}

#[test]
fn snapshot_uses_the_host_version_through_update_state_changes() {
    let fixture = RuntimeFixture::new();
    let service = &fixture.service;
    let initial = service.get_snapshot();
    assert_eq!(initial.app_version, initial.update_status.current_version);

    // The executable can have a different version from its shared-core crate.
    let mut status = UpdateStatusInfo::idle("9.8.7-host.1");
    assert_ne!(status.current_version, env!("CARGO_PKG_VERSION"));
    let snapshot = service.set_update_status(status.clone());
    assert_eq!(snapshot.app_version, "9.8.7-host.1");
    assert_eq!(snapshot.app_version, snapshot.update_status.current_version);

    status.state = UpdateState::Available;
    status.latest_version = Some("10.0.0".into());
    service.set_update_status(status);
    let snapshot = service.get_snapshot();
    assert_eq!(snapshot.app_version, "9.8.7-host.1");
    assert_eq!(snapshot.app_version, snapshot.update_status.current_version);
    assert_eq!(snapshot.update_status.latest_version.as_deref(), Some("10.0.0"));
}

#[test]
fn runtime_suppression_requeues_once_and_restores_the_same_unread_popup_without_duplicates() {
    let fixture = RuntimeFixture::new();
    let service = &fixture.service;
    fixture.ping("Visible before screen sharing");
    let original = service.get_active_popup().unwrap();
    fixture.ping("Queued after the visible message");
    let second = service.inner.lock().unwrap().persisted.pending_popups[0].id.clone();
    let mut events = service.subscribe();

    service.set_runtime_suppressed(true);
    service.requeue_active_popup();
    service.requeue_active_popup();
    service.tick_scheduler();
    assert!(service.get_active_popup().is_none());
    let persisted = fixture.store.load().unwrap();
    assert!(persisted.open_notification.is_none());
    assert_eq!(persisted.pending_popups.iter().map(|popup| popup.id.as_str()).collect::<Vec<_>>(),
        vec![original.id.as_str(), second.as_str()]);
    assert!(persisted.instant_pings.iter().all(|ping| ping.acknowledged_at_ms.is_none() && ping.snoozed_until_ms.is_none()));
    while let Ok(event) = events.try_recv() { assert!(!matches!(event, ServiceEvent::PopupTriggered(_))); }

    service.set_runtime_suppressed(false);
    service.set_runtime_suppressed(false);
    service.tick_scheduler();
    let restored = service.get_active_popup().unwrap();
    assert_eq!(restored.id, original.id);
    assert_eq!(restored.message, original.message);
    assert_eq!(restored.queued_remaining, 1);
    let mut restored_ids = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let ServiceEvent::PopupTriggered(popup) = event { restored_ids.push(popup.id); }
    }
    assert_eq!(restored_ids, vec![original.id]);
    assert!(service.get_snapshot().instant_pings.iter().all(|ping| ping.acknowledged_at_ms.is_none()));

    service.acknowledge_popup().unwrap();
    assert_eq!(service.get_active_popup().unwrap().id, second);
    service.acknowledge_popup().unwrap();
    service.tick_scheduler();
    assert!(service.get_active_popup().is_none());
    assert!(fixture.store.load().unwrap().pending_popups.is_empty());
}

#[test]
fn ending_screen_sharing_does_not_override_do_not_disturb() {
    let fixture = RuntimeFixture::new();
    let service = &fixture.service;
    fixture.ping("Keep unread until every suppression ends");
    let id = service.get_active_popup().unwrap().id;
    service.set_runtime_suppressed(true);
    service.requeue_active_popup();
    service.patch_preferences(PreferencesPatch { dnd_enabled: Some(true), ..Default::default() }).unwrap();

    service.set_runtime_suppressed(false);
    service.tick_scheduler();
    assert!(service.get_active_popup().is_none());
    assert_eq!(fixture.store.load().unwrap().pending_popups.len(), 1);
    service.patch_preferences(PreferencesPatch { dnd_enabled: Some(false), ..Default::default() }).unwrap();
    assert_eq!(service.get_active_popup().unwrap().id, id);
    assert!(service.get_snapshot().instant_pings[0].acknowledged_at_ms.is_none());
}

#[test]
fn mirroring_always_pauses_delivery_and_only_the_last_privacy_guard_can_resume_it() {
    let extended = PopupPrivacyState::default();
    let sharing = PopupPrivacyState { sharing_active: true, ..extended };
    let mirrored = PopupPrivacyState { display_mirrored: true, ..extended };
    let both = PopupPrivacyState { display_mirrored: true, sharing_active: true };

    for remaining in [mirrored, sharing] {
        let fixture = RuntimeFixture::new();
        let service = &fixture.service;
        let observe = |display: PopupPrivacyState| {
            let suppressed = display.suppresses_popup(service.hide_popup_when_screen_sharing());
            service.set_runtime_suppressed(suppressed);
            if suppressed { service.requeue_active_popup(); }
        };
        service.patch_preferences(PreferencesPatch {
            hide_popup_when_screen_sharing: Some(false), ..Default::default()
        }).unwrap();
        fixture.ping("First unread");
        let original = service.get_active_popup().unwrap().id;
        let mut events = service.subscribe();
        observe(extended);
        observe(sharing);
        assert_eq!(service.get_active_popup().unwrap().id, original);
        observe(mirrored);
        assert!(service.get_active_popup().is_none());
        fixture.ping("Second unread");
        observe(both);
        service.patch_preferences(PreferencesPatch {
            hide_popup_when_screen_sharing: Some(true), ..Default::default()
        }).unwrap();
        observe(both);
        observe(remaining);
        service.tick_scheduler();
        assert!(service.get_active_popup().is_none());
        assert_eq!(fixture.store.load().unwrap().pending_popups.len(), 2);

        service.patch_preferences(PreferencesPatch { dnd_enabled: Some(true), ..Default::default() }).unwrap();
        if remaining == mirrored {
            // Both preferences can be off while physical mirroring is still active.
            service.patch_preferences(PreferencesPatch {
                dnd_enabled: Some(false), hide_popup_when_screen_sharing: Some(false), ..Default::default()
            }).unwrap();
            observe(mirrored);
        } else {
            // Sharing has ended; do-not-disturb is now the only guard.
            observe(extended);
        }
        service.tick_scheduler();
        assert!(service.get_active_popup().is_none());
        while let Ok(event) = events.try_recv() {
            assert!(!matches!(event, ServiceEvent::PopupTriggered(_)));
        }
        if remaining == sharing {
            service.patch_preferences(PreferencesPatch { dnd_enabled: Some(false), ..Default::default() }).unwrap();
        }
        observe(extended);
        let mut delivered = Vec::new();
        while let Ok(event) = events.try_recv() {
            if let ServiceEvent::PopupTriggered(popup) = event { delivered.push(popup.id); }
        }
        assert_eq!(delivered, vec![original]);
        assert!(fixture.store.load().unwrap().instant_pings.iter().all(|p| p.acknowledged_at_ms.is_none()));
        service.acknowledge_popup().unwrap();
        assert_eq!(service.get_active_popup().unwrap().message, "Second unread");
    }
}

#[test]
fn screen_sharing_preserves_separate_occurrences_of_the_same_daily_reminder() {
    let fixture = RuntimeFixture::new();
    let service = &fixture.service;
    let reminder_id = service.create_reminder(CreateReminderInput {
        title: "Daily reminder with two unread slots".into(), target_contact_id: "self".into(),
        schedule: ScheduleRule::Daily { times: vec!["09:00".into(), "10:00".into()] },
    }).unwrap().reminders[0].reminder.id.clone();
    let date = Local::now().format("%Y-%m-%d").to_string();
    let earlier = format!("{date} 09:00");
    let later = format!("{date} 10:00");
    {
        // Seed the valid state reached when the first slot remains unread as
        // the second slot is delivered. Wall-clock waits would make this flaky.
        let mut inner = service.inner.lock().unwrap();
        let mut first = default_preview_popup(&inner.persisted, Utc::now().timestamp_millis());
        first.id = reminder_id.clone(); first.source_kind = PopupSourceKind::ScheduledReminder;
        first.is_preview = false; first.is_daily_reminder = true; first.occurrence_key = Some(earlier.clone());
        let mut second = first.clone(); second.occurrence_key = Some(later.clone());
        inner.active_popup = Some(first); inner.persisted.pending_popups.push(second);
    }
    service.set_runtime_suppressed(true);
    service.requeue_active_popup();
    service.requeue_active_popup();
    let persisted = fixture.store.load().unwrap();
    assert_eq!(persisted.pending_popups.iter().map(|p| p.occurrence_key.as_deref()).collect::<Vec<_>>(),
        vec![Some(earlier.as_str()), Some(later.as_str())]);
    service.set_runtime_suppressed(false);
    assert_eq!(service.get_active_popup().unwrap().occurrence_key.as_deref(), Some(earlier.as_str()));
    service.acknowledge_popup().unwrap();
    let next = service.get_active_popup().unwrap();
    assert_eq!(next.id, reminder_id);
    assert_eq!(next.occurrence_key.as_deref(), Some(later.as_str()));
}

#[test]
fn repeated_previews_resume_real_unread_messages_after_preview_ack_or_snooze() {
    for snooze in [false, true] {
        let fixture = RuntimeFixture::new();
        let service = &fixture.service;
        fixture.ping("Real unread message before preview");
        let original = service.get_active_popup().unwrap().id;
        fixture.ping("Next unread message");
        let second = service.inner.lock().unwrap().persisted.pending_popups[0].id.clone();
        for _ in 0..2 {
            assert!(service.trigger_preview_popup(None).is_preview);
            let inner = service.inner.lock().unwrap();
            assert_eq!(inner.persisted.pending_popups.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
                vec![original.as_str(), second.as_str()]);
            assert!(inner.persisted.pending_popups.iter().all(|p| !p.is_preview));
        }
        if snooze { service.snooze_popup(Some(5)).unwrap(); }
        else { service.acknowledge_popup().unwrap(); }
        assert_eq!(service.get_active_popup().unwrap().id, original);
        let state = service.get_snapshot();
        assert!(state.instant_pings.iter().all(|p| p.acknowledged_at_ms.is_none() && p.snoozed_until_ms.is_none()));
        assert_eq!(fixture.store.load().unwrap().open_notification.unwrap().id, original);
        service.acknowledge_popup().unwrap();
        assert_eq!(service.get_active_popup().unwrap().id, second);
    }
}
