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

fn once_at(dt: chrono::NaiveDateTime) -> ScheduleRule {
    ScheduleRule::Once { date: dt.format("%Y-%m-%d").to_string(), time: dt.format("%H:%M").to_string() }
}

fn create_self_reminder(service: &DearPingService, title: &str, schedule: ScheduleRule) -> String {
    let snap = service.create_reminder(CreateReminderInput {
        title: title.into(), target_contact_id: "self".into(), schedule,
    }).unwrap();
    snap.reminders.iter().find(|view| view.reminder.title == title).unwrap().reminder.id.clone()
}

fn set_dnd(service: &DearPingService, enabled: bool) {
    service.patch_preferences(PreferencesPatch { dnd_enabled: Some(enabled), ..Default::default() }).unwrap();
}

fn assert_queue_survives_restart(fx: &RuntimeFixture, mut expected: HashSet<String>, due: chrono::DateTime<Local>) {
    let restarted = DearPingService::new(fx.store.clone(), Arc::new(NoopSyncTransport)).unwrap();
    set_dnd(&restarted, false);
    while let Some(popup) = restarted.get_active_popup() {
        assert!(expected.remove(&popup.id), "unexpected or duplicate {}", popup.message);
        restarted.acknowledge_popup().unwrap();
    }
    assert!(expected.is_empty(), "missing notifications: {expected:?}");
    let reopened = DearPingService::new(fx.store.clone(), Arc::new(NoopSyncTransport)).unwrap();
    reopened.tick_scheduler_at(due + chrono::Duration::minutes(1));
    assert!(reopened.get_active_popup().is_none());
    assert_eq!(pending_popup_count(&fx.store.load().unwrap()), 0);
}

#[test]
fn reminder_queue_keeps_once_and_all_pings_overflowing_during_dnd_across_restart() {
    let fx = RuntimeFixture::new();
    set_dnd(&fx.service, true);
    let due = Local::now() + chrono::Duration::hours(1);
    let id = create_self_reminder(&fx.service, "one-time alarm", once_at(due.naive_local()));
    fx.service.tick_scheduler_at(due);
    for i in 0..MAX_PENDING_POPUPS { fx.ping(&format!("message {i}")); }
    let state = fx.store.load().unwrap();
    assert_eq!(state.pending_popups.len(), MAX_PENDING_POPUPS);
    assert_eq!(pending_popup_count(&state), MAX_PENDING_POPUPS + 1);
    let mut expected: HashSet<_> = state.instant_pings.into_iter().map(|ping| ping.id).collect();
    expected.insert(id);
    assert_eq!(expected.len(), MAX_PENDING_POPUPS + 1);
    assert_queue_survives_restart(&fx, expected, due);
}

#[test]
fn reminder_queue_delivers_every_once_occurrence_across_two_restarts() {
    let fx = RuntimeFixture::new();
    set_dnd(&fx.service, true);
    let due = Local::now() + chrono::Duration::hours(1);
    let expected: HashSet<_> = (0..MAX_PENDING_POPUPS + 3).map(|i| {
        create_self_reminder(&fx.service, &format!("once {i}"), once_at(due.naive_local()))
    }).collect();
    fx.service.tick_scheduler_at(due);
    assert_eq!(expected.len(), MAX_PENDING_POPUPS + 3);
    assert_eq!(fx.store.load().unwrap().deferred_once_reminders.len(), 3);
    assert_queue_survives_restart(&fx, expected, due);
}

#[test]
fn reminder_queue_upgrades_legacy_open_pending_and_snoozed_notifications_together() {
    let fx = RuntimeFixture::new();
    let due = Local::now() + chrono::Duration::minutes(2);
    let id = create_self_reminder(&fx.service, "snoozed once", once_at(due.naive_local()));
    fx.service.tick_scheduler_at(due);
    let occurrence = fx.service.get_active_popup().unwrap().occurrence_key;
    let snoozed = fx.service.snooze_popup(Some(10)).unwrap();
    let deadline = snoozed.reminders[0].reminder.snoozed_until_ms.unwrap();
    fx.ping("open");
    fx.ping("waiting");

    // The empty compact queue is omitted on disk, as in a 1.2.1 profile.
    let legacy: serde_json::Value = serde_json::from_slice(&std::fs::read(fx.store.path()).unwrap()).unwrap();
    assert!(legacy.get("deferred_once_reminders").is_none());
    assert_eq!(legacy["open_notification"]["message"], "open");
    assert_eq!(legacy["pending_popups"][0]["message"], "waiting");
    let upgraded = DearPingService::new(fx.store.clone(), Arc::new(NoopSyncTransport)).unwrap();
    upgraded.tick_scheduler();
    for message in ["open", "waiting"] {
        assert_eq!(upgraded.get_active_popup().unwrap().message, message);
        upgraded.acknowledge_popup().unwrap();
    }
    assert!(upgraded.get_active_popup().is_none());

    let reopened = DearPingService::new(fx.store.clone(), Arc::new(NoopSyncTransport)).unwrap();
    let snapshot = reopened.get_snapshot();
    assert_eq!(snapshot.profile.device_id, snoozed.profile.device_id);
    assert_eq!(snapshot.reminders[0].reminder.snoozed_until_ms, Some(deadline));
    assert!(snapshot.reminders[0].next_trigger_label.is_some());
    let inner = reopened.inner.lock().unwrap();
    assert!(inner.persisted.deferred_once_reminders.is_empty());
    assert!(devices::due_reminder_snoozes(&inner, deadline - 1).is_empty());
    let followups = devices::due_reminder_snoozes(&inner, deadline);
    assert_eq!(followups.len(), 1);
    assert_eq!(followups[0].id, id);
    assert_eq!(followups[0].occurrence_key, occurrence);
    assert!(followups[0].is_snooze_followup);
}

#[test]
fn reminder_queue_restores_compact_once_occurrences_with_current_title_and_honors_receipts() {
    let fx = RuntimeFixture::new();
    set_dnd(&fx.service, true);
    let due = Local::now() + chrono::Duration::hours(1);
    let time = once_at(due.naive_local());
    for i in 0..MAX_PENDING_POPUPS + 3 {
        create_self_reminder(&fx.service, &format!("once {i}"), time.clone());
    }
    fx.service.tick_scheduler_at(due);
    let state = fx.store.load().unwrap();
    assert_eq!(state.pending_popups.len(), MAX_PENDING_POPUPS);
    assert_eq!(state.deferred_once_reminders.len(), 3);
    let edited = state.deferred_once_reminders[0].reminder_id.clone();
    let cancelled = state.deferred_once_reminders[1].reminder_id.clone();
    fx.service.patch_reminder(PatchReminderInput { id: edited.clone(), title: Some("new title".into()),
        schedule: None, target_contact_id: None, expected_target_contact_id: None }).unwrap();
    fx.service.toggle_reminder(&cancelled, false).unwrap();

    let restarted = DearPingService::new(fx.store.clone(), Arc::new(NoopSyncTransport)).unwrap();
    set_dnd(&restarted, false);
    let queued = fx.store.load().unwrap();
    assert!(queued.pending_popups.iter().any(|popup| popup.id == edited));
    let mut seen = HashSet::new();
    while let Some(popup) = restarted.get_active_popup() {
        assert_ne!(popup.id, cancelled);
        if popup.id == edited { assert_eq!(popup.message, "new title"); }
        assert!(seen.insert(popup.id));
        restarted.acknowledge_popup().unwrap();
    }
    assert_eq!(seen.len(), MAX_PENDING_POPUPS + 2);
    assert!(seen.contains(&edited));
    assert!(fx.store.load().unwrap().deferred_once_reminders.is_empty());
}

#[test]
fn reminder_queue_pausing_snoozed_once_cancels_its_receipt_through_restart_and_rescheduling() {
    let fx = RuntimeFixture::new();
    let due = Local::now() + chrono::Duration::hours(1);
    let id = create_self_reminder(&fx.service, "one-time alarm", once_at(due.naive_local()));
    fx.service.tick_scheduler_at(due);
    let snoozed = fx.service.snooze_popup(Some(1)).unwrap();
    let deadline = snoozed.reminders[0].reminder.snoozed_until_ms.unwrap();
    let paused = fx.service.toggle_reminder(&id, false).unwrap();
    assert!(!paused.reminders[0].reminder.enabled);
    assert!(paused.reminders[0].reminder.snoozed_until_ms.is_none());
    let restarted = DearPingService::new(fx.store.clone(), Arc::new(NoopSyncTransport)).unwrap();
    {
        let inner = restarted.inner.lock().unwrap();
        assert!(devices::due_reminder_snoozes(&inner, deadline + 1).is_empty());
    }
    restarted.tick_scheduler();
    assert!(restarted.get_active_popup().is_none());
    assert_eq!(restarted.toggle_reminder(&id, true).unwrap_err(), "once_time_in_past");

    let future = once_at(due.naive_local() + chrono::Duration::days(1));
    let changed = restarted.patch_reminder(PatchReminderInput { id, title: None, schedule: Some(future),
        target_contact_id: None, expected_target_contact_id: None }).unwrap();
    assert!(changed.reminders[0].reminder.enabled);
    assert!(changed.reminders[0].next_trigger_label.is_some());
}

#[test]
fn reminder_queue_completed_once_cannot_be_resumed_without_a_new_time() {
    let fx = RuntimeFixture::new();
    let due = Local::now() + chrono::Duration::hours(1);
    let id = create_self_reminder(&fx.service, "done", once_at(due.naive_local()));
    fx.service.tick_scheduler_at(due);
    fx.service.acknowledge_popup().unwrap();
    assert_eq!(fx.service.toggle_reminder(&id, true).unwrap_err(), "once_time_in_past");
    assert!(!fx.service.get_snapshot().reminders[0].reminder.enabled);

    // A prior release saved enabled=true when the user tried to resume this
    // exact occurrence. It had no compact queue field.
    let mut legacy = serde_json::to_value(fx.store.load().unwrap()).unwrap();
    legacy.as_object_mut().unwrap().remove("deferred_once_reminders");
    legacy["reminders"][0]["enabled"] = true.into();
    fx.store.save(&serde_json::from_value(legacy).unwrap()).unwrap();
    let restarted = DearPingService::new(fx.store.clone(), Arc::new(NoopSyncTransport)).unwrap();
    restarted.tick_scheduler();
    assert!(!restarted.get_snapshot().reminders[0].reminder.enabled);
    assert!(restarted.get_active_popup().is_none());
}

#[test]
fn reminder_queue_edit_and_pause_apply_to_daily_popups_waiting_under_dnd() {
    for pause in [true, false] {
        let fx = RuntimeFixture::new();
        set_dnd(&fx.service, true);
        let now = Local::now();
        let times = vec![now.format("%H:%M").to_string()];
        let id = create_self_reminder(&fx.service, "old title", ScheduleRule::Daily { times });
        fx.service.tick_scheduler_at(now);
        assert_eq!(fx.store.load().unwrap().pending_popups.len(), 1);
        fx.service.patch_reminder(PatchReminderInput { id: id.clone(), title: Some("current title".into()),
            schedule: None, target_contact_id: None, expected_target_contact_id: None }).unwrap();
        if pause { fx.service.toggle_reminder(&id, false).unwrap(); }
        let restarted = DearPingService::new(fx.store.clone(), Arc::new(NoopSyncTransport)).unwrap();
        set_dnd(&restarted, false);
        assert_eq!(restarted.get_active_popup().map(|popup| popup.message), (!pause).then(|| "current title".to_owned()));
    }
}

#[test]
fn restored_queue_presents_an_elapsed_remote_snooze_as_a_followup() {
    let fx = RuntimeFixture::new();
    set_dnd(&fx.service, true);
    let due = Local::now() + chrono::Duration::hours(1);
    let id = create_self_reminder(&fx.service, "deferred once", once_at(due.naive_local()));
    // Restore an ordinary persisted reminder that fell due during shutdown.
    let mut before_due = fx.store.load().unwrap();
    let earlier = Local::now() - chrono::Duration::minutes(10);
    let reminder = &mut before_due.reminders[0];
    reminder.schedule = once_at(earlier.naive_local());
    reminder.created_at_ms = earlier.timestamp_millis() - 60_000;
    reminder.updated_at_ms = reminder.created_at_ms;
    fx.store.save(&before_due).unwrap();
    let offline = DearPingService::new(fx.store.clone(), Arc::new(NoopSyncTransport)).unwrap();
    offline.tick_scheduler();

    // This computer kept the original popup queued. Another computer snoozed
    // it, and the receipt arrived after the deadline.
    let mut saved = fx.store.load().unwrap();
    let occurrence = saved.pending_popups[0].occurrence_key.clone();
    let now_ms = Utc::now().timestamp_millis();
    saved.notification_receipts.push(device_sync::NotificationReceipt {
        ref_id: id.clone(), source_kind: PopupSourceKind::ScheduledReminder, occurrence_key: occurrence.clone(),
        status: ReceiptStatus::Snoozed, timestamp_ms: now_ms - 90_000, snoozed_until_ms: Some(now_ms - 30_000),
    });
    fx.store.save(&saved).unwrap();
    let restarted = DearPingService::new(fx.store.clone(), Arc::new(NoopSyncTransport)).unwrap();
    set_dnd(&restarted, false);
    let popup = restarted.get_active_popup().expect("the elapsed reminder should be delivered");
    assert_eq!(popup.id, id);
    assert_eq!(popup.occurrence_key, occurrence);
    assert!(popup.is_snooze_followup);
    assert_eq!(popup.header_label, "定时提醒 · 稍后提醒");
    restarted.acknowledge_popup().unwrap();
    restarted.tick_scheduler();
    assert!(restarted.get_active_popup().is_none());
}
