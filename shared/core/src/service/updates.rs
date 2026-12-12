use super::*;
use crate::domain::{NotificationRef, UpdateReminder};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// Reminder choices offered by the island.
pub const UPDATE_REMINDER_DAYS: [u32; 4] = [1, 3, 5, 7];

/// What an update notice asks the user to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateNoticeKind {
    /// Download a newer version.
    Available,
    /// Install a version that has finished downloading.
    Ready,
}

impl UpdateNoticeKind {
    fn source_kind(self) -> PopupSourceKind {
        match self {
            Self::Available => PopupSourceKind::UpdateAvailable,
            Self::Ready => PopupSourceKind::UpdateReady,
        }
    }

    fn from_source_kind(kind: &PopupSourceKind) -> Option<Self> {
        match kind {
            PopupSourceKind::UpdateAvailable => Some(Self::Available),
            PopupSourceKind::UpdateReady => Some(Self::Ready),
            _ => None,
        }
    }
}

/// Versions come from a signed feed, but they are still shown in the island.
fn valid_version(version: &str) -> bool {
    (1..=32).contains(&version.len())
        && version.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
}

fn update_notice(state: &PersistedState, kind: UpdateNoticeKind, version: &str, now_ms: i64) -> PopupPayload {
    let (label, stage) = match kind {
        UpdateNoticeKind::Available => ("发现新版本", "available"),
        UpdateNoticeKind::Ready => ("新版本已下载", "ready"),
    };
    PopupPayload {
        id: format!("update-{stage}-{version}"),
        occurrence_key: Some(uuid::Uuid::new_v4().to_string()),
        source_kind: kind.source_kind(),
        header_label: label.to_string(),
        message: version.to_string(),
        avatar_id: state.profile.avatar_id.clone(),
        custom_avatar_url: state.profile.custom_avatar_url.clone(),
        sender_name: "DearPing".to_string(),
        created_at_ms: now_ms,
        is_snooze_followup: false,
        origin_contact_id: None,
        auto_expand: state.preferences.auto_expand_popup,
        is_preview: false,
        is_default_preview: false,
        queued_remaining: 0,
        is_daily_reminder: false,
        relation: None,
        reply_to_message: None,
    }
}

/// Keep an update notice that gave up the surface. Only the newest one is kept.
pub(super) fn hold_update_notice(inner: &mut InnerState, mut notice: PopupPayload) {
    notice.queued_remaining = 0;
    inner.update_notice = Some(notice);
}

/// Unread messages go first; the update notice waits for an idle surface.
pub(super) fn take_held_update_notice(inner: &mut InnerState) -> Option<PopupPayload> {
    let notice = inner.update_notice.as_ref()?;
    if !can_present_popup(inner, notice) { return None; }
    inner.update_notice.take()
}

impl DearPingService {
    /// Present an update notice, or hold it until the island is free. Returns
    /// false, without showing anything, while the user's reminder for this
    /// version is still pending and `respect_reminder` is set.
    pub fn show_update_notice(&self, kind: UpdateNoticeKind, version: &str, respect_reminder: bool) -> bool {
        if !valid_version(version) { return false; }
        let now_ms = Utc::now().timestamp_millis();
        let (popup, dismissed, snapshot) = {
            let mut inner = self.inner.lock().unwrap();
            let deferred = inner.persisted.update_reminder.as_ref()
                .is_some_and(|r| r.version == version && r.remind_at_ms > now_ms);
            if respect_reminder && deferred { return false; }
            let mut notice = update_notice(&inner.persisted, kind, version, now_ms);
            let active = inner.active_popup.as_ref();
            if active.into_iter().chain(inner.update_notice.iter()).any(|p| p.id == notice.id) {
                return true;
            }
            // A later stage can replace an earlier notice as long as the
            // presentation guard still permits it.
            let replaces = active.is_some_and(|p| p.source_kind.is_update_notice());
            let idle = active.is_none();
            inner.update_notice = None;
            if (replaces || idle) && can_present_popup(&inner, &notice) {
                notice.queued_remaining = pending_popup_count(&inner.persisted);
                inner.active_popup = Some(notice.clone());
                (Some(notice), false, build_snapshot(&inner))
            } else {
                if replaces { inner.active_popup = None; }
                hold_update_notice(&mut inner, notice);
                (None, replaces, build_snapshot(&inner))
            }
        };
        if let Some(popup) = popup { let _ = self.events_tx.send(ServiceEvent::PopupTriggered(popup)); }
        else if dismissed { let _ = self.events_tx.send(ServiceEvent::PopupDismissed); }
        self.emit_state_changed(snapshot);
        true
    }

    /// Close the update notice the user answered. `remind_days` defers this
    /// version; `None` clears any earlier reminder. Returns the answered notice,
    /// or `None` when it was no longer showing.
    pub fn resolve_update_notice(&self, expected: &NotificationRef, remind_days: Option<u32>)
        -> Result<Option<(UpdateNoticeKind, String)>, String> {
        if remind_days.is_some_and(|days| !UPDATE_REMINDER_DAYS.contains(&days)) {
            return Err("invalid_update_reminder".into());
        }
        let now_ms = Utc::now().timestamp_millis();
        let (answered, next, snapshot) = {
            let mut inner = self.inner.lock().unwrap();
            let Some(active) = inner.active_popup.as_ref() else { return Ok(None); };
            let Some(kind) = UpdateNoticeKind::from_source_kind(&active.source_kind) else { return Ok(None); };
            if active.id != expected.id || active.occurrence_key != expected.occurrence_key { return Ok(None); }
            let checkpoint = inner.clone();
            let version = inner.active_popup.take().map(|p| p.message).unwrap_or_default();
            inner.persisted.update_reminder = remind_days.map(|days| UpdateReminder {
                version: version.clone(),
                remind_at_ms: now_ms + i64::from(days) * DAY_MS,
            });
            let next = pop_next_pending_popup(&mut inner, now_ms);
            self.save_transaction(&mut inner, checkpoint)?;
            ((kind, version), next, build_snapshot(&inner))
        };
        if let Some(popup) = next { let _ = self.events_tx.send(ServiceEvent::PopupTriggered(popup)); }
        else { let _ = self.events_tx.send(ServiceEvent::PopupDismissed); }
        self.emit_state_changed(snapshot);
        Ok(Some(answered))
    }

    /// The updater no longer offers an answer (it is installing, was cancelled or failed).
    pub fn clear_update_notice(&self) {
        let now_ms = Utc::now().timestamp_millis();
        let (closed, next, snapshot) = {
            let mut inner = self.inner.lock().unwrap();
            let held = inner.update_notice.take().is_some();
            let closed = inner.active_popup.as_ref().is_some_and(|p| p.source_kind.is_update_notice());
            if !closed && !held { return; }
            let mut next = None;
            if closed {
                inner.active_popup = None;
                // The update is over either way. Roll back just the attempted
                // promotion if the queued message cannot be saved yet.
                let checkpoint = inner.clone();
                next = pop_next_pending_popup(&mut inner, now_ms);
                if next.is_some() {
                    if let Err(error) = self.save_transaction(&mut inner, checkpoint) {
                        tracing::warn!(%error, "Failed to persist the notification after an update notice");
                        next = None;
                    }
                }
            }
            (closed, next, build_snapshot(&inner))
        };
        if let Some(popup) = next { let _ = self.events_tx.send(ServiceEvent::PopupTriggered(popup)); }
        else if closed { let _ = self.events_tx.send(ServiceEvent::PopupDismissed); }
        self.emit_state_changed(snapshot);
    }

    pub fn due_update_reminder(&self, now_ms: i64) -> Option<UpdateReminder> {
        self.inner.lock().unwrap().persisted.update_reminder.as_ref()
            .filter(|reminder| reminder.remind_at_ms <= now_ms).cloned()
    }

    /// The native driver holds the offer until the user answers. A restart
    /// loses that in-memory offer, so keep the due reminder on disk meanwhile.
    pub fn needs_native_update_reoffer(&self, now_ms: i64) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.persisted.update_reminder.as_ref().is_some_and(|r| r.remind_at_ms <= now_ms)
            && inner.update_notice.is_none()
            && !inner.active_popup.as_ref().is_some_and(|p| p.source_kind.is_update_notice())
    }

    /// Clear only the accepted reminder. An updater callback or user action
    /// may have stored a new reminder while the platform handled the old one.
    pub fn finish_update_reminder(&self, expected: &UpdateReminder) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap();
        if inner.persisted.update_reminder.as_ref() != Some(expected) { return Ok(()); }
        let checkpoint = inner.clone();
        inner.persisted.update_reminder = None;
        self.save_transaction(&mut inner, checkpoint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{StateStore, StorageError};
    use crate::sync::NoopSyncTransport;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct MemoryStore {
        state: Mutex<PersistedState>,
        fail: AtomicBool,
    }
    impl StateStore for MemoryStore {
        fn load(&self) -> Result<PersistedState, StorageError> { Ok(self.state.lock().unwrap().clone()) }
        fn save(&self, state: &PersistedState) -> Result<(), StorageError> {
            if self.fail.load(Ordering::SeqCst) {
                return Err(std::io::Error::other("disk full").into());
            }
            *self.state.lock().unwrap() = state.clone();
            Ok(())
        }
    }

    fn fixture(state: PersistedState) -> (DearPingService, Arc<MemoryStore>) {
        let store = Arc::new(MemoryStore { state: Mutex::new(state), fail: AtomicBool::new(false) });
        let service = DearPingService::new(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
        (service, store)
    }

    fn service() -> DearPingService {
        fixture(PersistedState::new_default()).0
    }

    fn reference(popup: &PopupPayload) -> NotificationRef {
        NotificationRef { id: popup.id.clone(), occurrence_key: popup.occurrence_key.clone() }
    }

    #[test]
    fn update_notice_is_local_and_never_written() {
        let service = service();
        assert!(service.show_update_notice(UpdateNoticeKind::Available, "1.3.0", true));
        let active = service.get_active_popup().unwrap();
        assert_eq!(active.source_kind, PopupSourceKind::UpdateAvailable);
        assert_eq!(active.message, "1.3.0");
        let inner = service.inner.lock().unwrap();
        assert!(inner.persisted.pending_popups.is_empty());
        assert!(inner.persisted.notification_receipts.is_empty());
        drop(inner);
        // Saving for another reason must not record the notice for restart.
        let mut inner = service.inner.lock().unwrap();
        service.save_inner(&mut inner).unwrap();
        assert!(inner.persisted.open_notification.is_none());
    }

    #[test]
    fn reminder_defers_only_the_same_version_until_due() {
        let service = service();
        service.show_update_notice(UpdateNoticeKind::Available, "1.3.0", true);
        let active = service.get_active_popup().unwrap();
        assert!(service.resolve_update_notice(&reference(&active), Some(2)).is_err());
        let answered = service.resolve_update_notice(&reference(&active), Some(3)).unwrap();
        assert_eq!(answered, Some((UpdateNoticeKind::Available, "1.3.0".to_string())));
        assert!(service.get_active_popup().is_none());
        let reminder = service.inner.lock().unwrap().persisted.update_reminder.clone().unwrap();
        let now = Utc::now().timestamp_millis();
        assert!((reminder.remind_at_ms - now - 3 * DAY_MS).abs() < 60_000);

        // Scheduled checks stay quiet; a user check or a newer version still shows.
        assert!(!service.show_update_notice(UpdateNoticeKind::Ready, "1.3.0", true));
        assert!(service.get_active_popup().is_none());
        assert!(service.show_update_notice(UpdateNoticeKind::Available, "1.3.1", true));
        let newer = service.get_active_popup().unwrap();
        service.resolve_update_notice(&reference(&newer), None).unwrap();
        assert!(service.inner.lock().unwrap().persisted.update_reminder.is_none());

        service.inner.lock().unwrap().persisted.update_reminder =
            Some(UpdateReminder { version: "1.3.1".into(), remind_at_ms: now + 1_000 });
        assert!(service.due_update_reminder(now).is_none());
        let expired = service.due_update_reminder(now + 1_000).unwrap();
        let next = UpdateReminder { version: expired.version.clone(), remind_at_ms: now + 2_000 };
        service.inner.lock().unwrap().persisted.update_reminder = Some(next.clone());
        service.finish_update_reminder(&expired).unwrap();
        assert_eq!(service.due_update_reminder(now + 2_000), Some(next.clone()));
        service.finish_update_reminder(&next).unwrap();
        assert!(service.due_update_reminder(now + 2_000).is_none());
    }

    #[test]
    fn update_notice_waits_behind_messages_and_dnd() {
        let service = service();
        let preview = service.trigger_preview_popup(None);
        assert!(service.show_update_notice(UpdateNoticeKind::Available, "1.3.0", true));
        assert_eq!(service.get_active_popup().unwrap().id, preview.id);
        // Answering the message brings the update notice forward.
        service.acknowledge_popup_for(Some(reference(&preview))).unwrap();
        let notice = service.get_active_popup().unwrap();
        assert_eq!(notice.source_kind, PopupSourceKind::UpdateAvailable);

        // The ready stage replaces the available stage in place.
        assert!(service.show_update_notice(UpdateNoticeKind::Ready, "1.3.0", false));
        let ready = service.get_active_popup().unwrap();
        assert_eq!(ready.source_kind, PopupSourceKind::UpdateReady);
        assert_eq!(service.resolve_update_notice(&reference(&notice), Some(1)).unwrap(), None);

        // Do not disturb holds it; ending the updater session drops it.
        service.clear_update_notice();
        assert!(service.get_active_popup().is_none());
        service.inner.lock().unwrap().persisted.preferences.dnd_enabled = true;
        assert!(service.show_update_notice(UpdateNoticeKind::Ready, "1.3.0", true));
        assert!(service.get_active_popup().is_none());
        assert!(service.inner.lock().unwrap().update_notice.is_some());
        service.clear_update_notice();
        assert!(service.inner.lock().unwrap().update_notice.is_none());
    }

    #[test]
    fn rejects_unexpected_versions_and_local_answers() {
        let service = service();
        assert!(!service.show_update_notice(UpdateNoticeKind::Available, "1.3.0<script>", false));
        assert!(!service.show_update_notice(UpdateNoticeKind::Available, "", false));
        service.show_update_notice(UpdateNoticeKind::Available, "1.3.0", false);
        let notice = service.get_active_popup().unwrap();
        assert!(service.reply_popup_for("hi".into(), Some(reference(&notice))).is_err());
        // Other popup commands cannot close the native updater's only offer.
        service.snooze_popup_for(Some(10), Some(reference(&notice))).unwrap();
        service.acknowledge_popup_for(Some(reference(&notice))).unwrap();
        assert_eq!(service.get_active_popup().unwrap().id, notice.id);
        service.resolve_update_notice(&reference(&notice), Some(1)).unwrap();
        let inner = service.inner.lock().unwrap();
        assert!(inner.persisted.notification_receipts.is_empty());
        assert!(inner.persisted.history.is_empty());
    }

    #[test]
    fn stale_answer_cannot_resolve_a_new_offer_of_the_same_version() {
        let service = service();
        service.show_update_notice(UpdateNoticeKind::Available, "1.3.0", true);
        let old = service.get_active_popup().unwrap();
        service.resolve_update_notice(&reference(&old), Some(1)).unwrap();
        // A manual check intentionally bypasses the reminder.
        service.show_update_notice(UpdateNoticeKind::Available, "1.3.0", false);
        let new = service.get_active_popup().unwrap();
        assert_eq!(old.id, new.id);
        assert_ne!(old.occurrence_key, new.occurrence_key);
        service.show_update_notice(UpdateNoticeKind::Available, "1.3.0", false);
        assert_eq!(service.get_active_popup().unwrap().occurrence_key, new.occurrence_key);
        assert_eq!(service.resolve_update_notice(&reference(&old), None).unwrap(), None);
        assert_eq!(service.resolve_update_notice(&reference(&new), None).unwrap(),
            Some((UpdateNoticeKind::Available, "1.3.0".into())));
    }

    #[test]
    fn failed_queue_or_dnd_actions_keep_the_waiting_offer_retryable() {
        for action in ["ack", "snooze", "disable_dnd"] {
            let (service, store) = fixture(PersistedState::new_default());
            let preview = if action == "disable_dnd" {
                service.patch_preferences(PreferencesPatch { dnd_enabled: Some(true), ..Default::default() }).unwrap();
                None
            } else {
                Some(service.trigger_preview_popup(None))
            };
            let act = || match action {
                "ack" => service.acknowledge_popup_for(preview.as_ref().map(reference)),
                "snooze" => service.snooze_popup_for(Some(10), preview.as_ref().map(reference)),
                _ => service.patch_preferences(PreferencesPatch { dnd_enabled: Some(false), ..Default::default() }),
            };
            service.show_update_notice(UpdateNoticeKind::Ready, "1.3.0", true);
            store.fail.store(true, Ordering::SeqCst);
            assert!(act().is_err());
            assert_eq!(service.get_active_popup().map(|p| p.id), preview.as_ref().map(|p| p.id.clone()));
            store.fail.store(false, Ordering::SeqCst);
            act().unwrap();
            assert_eq!(service.get_active_popup().unwrap().source_kind, PopupSourceKind::UpdateReady);
        }
    }

    #[test]
    fn closing_an_update_retries_queued_message_promotion_after_disk_recovery() {
        let (service, store) = fixture(PersistedState::new_default());
        service.show_update_notice(UpdateNoticeKind::Ready, "1.3.0", true);
        service.send_instant_ping(SendInstantPingInput {
            content: "Unread".into(), target_contact_id: "self".into(), ..Default::default()
        }).unwrap();
        assert_eq!(store.load().unwrap().pending_popups.len(), 1);
        store.fail.store(true, Ordering::SeqCst);
        service.clear_update_notice();
        assert!(service.get_active_popup().is_none());
        assert_eq!(service.inner.lock().unwrap().persisted.pending_popups.len(), 1);
        store.fail.store(false, Ordering::SeqCst);
        service.tick_scheduler();
        assert_eq!(service.get_active_popup().unwrap().message, "Unread");
        assert_eq!(store.load().unwrap().open_notification.unwrap().message, "Unread");
    }

    #[test]
    fn update_notices_do_not_wait_for_contact_sync_but_resume_after_privacy() {
        let mut state = PersistedState::new_default();
        state.contacts[1].pairing_secret = "local-test-contact".into();
        let (service, _) = fixture(state);
        service.handle_sync_inbound(SyncInbound::ContactSyncStarted);
        assert!(!service.inner.lock().unwrap().contact_waiting.is_empty());
        service.show_update_notice(UpdateNoticeKind::Available, "1.3.0", true);
        assert_eq!(service.get_active_popup().unwrap().source_kind, PopupSourceKind::UpdateAvailable);
        service.handle_sync_inbound(SyncInbound::ContactSyncStarted);
        assert_eq!(service.get_active_popup().unwrap().source_kind, PopupSourceKind::UpdateAvailable);

        service.set_runtime_suppressed(true);
        service.show_update_notice(UpdateNoticeKind::Ready, "1.3.0", true);
        assert!(service.get_active_popup().is_none());
        service.tick_scheduler();
        assert!(service.get_active_popup().is_none());
        service.set_runtime_suppressed(false);
        assert_eq!(service.get_active_popup().unwrap().source_kind, PopupSourceKind::UpdateReady);
        service.requeue_active_popup();
        assert!(service.get_active_popup().is_none());
        service.tick_scheduler();
        assert_eq!(service.get_active_popup().unwrap().source_kind, PopupSourceKind::UpdateReady);
    }
}
