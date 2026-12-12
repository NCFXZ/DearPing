use super::*;
use crate::device_sync::{self, DeviceWireSnapshot, LinkedDevice, NotificationReceipt, ReceiptStatus};
use crate::storage::StorageError;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

impl DearPingService {
    pub(super) fn save_inner(&self, inner: &mut InnerState) -> Result<(), StorageError> {
        inner.persisted.open_notification = inner.active_popup.as_ref()
            .filter(|p| !p.is_preview && !p.source_kind.is_update_notice()).cloned();
        device_sync::capture_changes(&mut inner.persisted);
        self.store.save(&inner.persisted)
    }

    /// User-triggered mutations are published only after saving. On failure
    /// restore all local state so a later successful operation cannot leak them.
    pub(super) fn save_transaction(&self, inner:&mut InnerState, checkpoint:InnerState)->Result<(),String> {
        if let Err(error)=self.save_inner(inner) { *inner=checkpoint;return Err(error.to_string()); }
        Ok(())
    }

    pub(super) fn emit_state_changed(&self, snapshot: AppStateSnapshot) {
        self.publish_pending_contact_requests();
        self.publish_device_state(false);
        let authorized = { let inner = self.inner.lock().unwrap(); membership_ready(&inner) };
        if authorized { self.transport.authorize_devices(snapshot.profile.device_id.clone()); }
        if snapshot.device_sync.ready { self.transport.activate_sync(snapshot.profile.device_id.clone()); }
        let _ = self.events_tx.send(ServiceEvent::StateChanged(snapshot));
    }

    pub(super) fn publish_device_state(&self, force: bool) {
        let outgoing = {
            let mut inner = self.inner.lock().unwrap();
            let Some(room) = device_sync::device_room(&inner.persisted) else { return; };
            let Some(snapshot) = device_sync::wire_snapshot(&inner.persisted) else { return; };
            let hash = hex::encode(Sha256::digest(serde_json::to_vec(&snapshot).unwrap()));
            if !force && inner.last_device_published.as_ref() == Some(&hash) { return; }
            inner.last_device_published = Some(hash);
            (room, snapshot)
        };
        self.transport.publish_devices(outgoing.0, outgoing.1);
    }

    pub fn create_my_device_code(&self, device_name: String) -> Result<String, String> {
        let name = checked_device_name(&device_name)?;
        let (code, snapshot, newly_enabled) = {
            let mut inner = self.inner.lock().unwrap();
            let checkpoint=inner.clone();
            if inner.persisted.device_sync.removed { return Err("device_removed".into()); }
            if inner.persisted.device_sync.joining { return Err("device_sync_pending".into()); }
            let newly_enabled = inner.persisted.device_sync.pairing_code.is_empty();
            if newly_enabled {
                inner.persisted.device_sync.pairing_code = device_sync::generate_device_code();
                inner.persisted.device_sync.user_id = device_sync::device_room(&inner.persisted).unwrap().room_id;
                inner.devices_ready = true; // A single device has no remote receipts to catch up with yet.
            }
            update_local_member(&mut inner.persisted, name);
            self.save_transaction(&mut inner,checkpoint)?;
            (inner.persisted.device_sync.pairing_code.clone(), build_snapshot(&inner), newly_enabled)
        };
        if newly_enabled { self.reconfigure_sync_transport(); }
        self.publish_device_state(true);
        self.emit_state_changed(snapshot);
        Ok(code)
    }

    pub fn join_my_devices(&self, code: String, device_name: String) -> Result<AppStateSnapshot, String> {
        let code = device_sync::normalize_device_code(&code)?;
        let name = checked_device_name(&device_name)?;
        let snapshot = {
            let mut inner = self.inner.lock().unwrap();
            let checkpoint=inner.clone();
            let was_removed = inner.persisted.device_sync.removed;
            if inner.persisted.device_sync.pairing_code == code && !was_removed {
                update_local_member(&mut inner.persisted, name);
            } else {
                if !was_removed && inner.persisted.device_sync.members.len() > 1 { return Err("device_already_linked".into()); }
                // Rejoining is explicit enrollment with a fresh ID; stale snapshots keep the old ID revoked.
                if was_removed { inner.persisted.profile.device_id = uuid::Uuid::new_v4().to_string(); }
                inner.persisted.device_sync = device_sync::DeviceSyncState {
                    pairing_code: code, device_name: name.clone(), joining: true, ..Default::default()
                };
                inner.persisted.device_sync.user_id = device_sync::device_room(&inner.persisted).unwrap().room_id;
                update_local_member(&mut inner.persisted, name);
            }
            inner.devices_ready = false;
            inner.device_barrier = false;
            inner.device_received.clear();
            inner.device_pending_snapshots.clear();
            inner.device_membership_confirmed = false;
            defer_sync_popup(&mut inner);
            self.save_transaction(&mut inner,checkpoint)?;
            build_snapshot(&inner)
        };
        self.reconfigure_sync_transport();
        self.publish_device_state(true);
        let _ = self.events_tx.send(ServiceEvent::PopupDismissed);
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    pub fn rename_my_device(&self, device_name: String) -> Result<AppStateSnapshot, String> {
        let name = checked_device_name(&device_name)?;
        let snapshot = {
            let mut inner = self.inner.lock().unwrap();
            let checkpoint=inner.clone();
            update_local_member(&mut inner.persisted, name);
            self.save_transaction(&mut inner,checkpoint)?;
            build_snapshot(&inner)
        };
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    pub(super) fn handle_device_sync_started(&self) {
        let (snapshot, pause_popups) = {
            let mut inner = self.inner.lock().unwrap();
            if inner.persisted.device_sync.pairing_code.is_empty() { return; }
            inner.devices_ready = false;
            inner.device_barrier = false;
            inner.device_received.clear();
            inner.device_pending_snapshots.clear();
            inner.device_membership_confirmed = false;
            // Still perform the transport preflight for a group containing
            // only this device. There are no remote receipts to wait for locally.
            let group = &inner.persisted.device_sync;
            let pause_popups = group.removed || group.joining || group.members.len() > 1;
            if pause_popups {
                defer_sync_popup(&mut inner);
                let _ = self.save_inner(&mut inner);
            }
            (build_snapshot(&inner), pause_popups)
        };
        if pause_popups { let _ = self.events_tx.send(ServiceEvent::PopupDismissed); }
        self.emit_state_changed(snapshot);
    }

    pub fn remove_my_device(&self, device_id: String) -> Result<AppStateSnapshot, String> {
        let snapshot = {
            let mut inner = self.inner.lock().unwrap();
            if device_id == inner.persisted.profile.device_id { return Err("cannot_remove_current_device".into()); }
            if inner.persisted.device_sync.removed || inner.persisted.device_sync.pairing_code.is_empty() { return Err("device_not_linked".into()); }
            if inner.persisted.device_sync.removed_members.contains_key(&device_id) { return Ok(build_snapshot(&inner)); }
            if !inner.persisted.device_sync.members.contains_key(&device_id) { return Err("device_not_found".into()); }
            let checkpoint = inner.persisted.clone();
            let own_id = inner.persisted.profile.device_id.clone();
            inner.persisted.device_sync.clock = inner.persisted.device_sync.clock.saturating_add(1).max(Utc::now().timestamp_millis() as u64);
            let version = device_sync::RecordVersion { counter: inner.persisted.device_sync.clock, device_id: own_id.clone() };
            inner.persisted.device_sync.removed_members.insert(device_id.clone(), version);
            inner.persisted.device_sync.members.remove(&device_id);
            // Retain already-shared data under a remaining member's version. Later writes from
            // the revoked device (also when relayed by a stale peer) are never accepted.
            let keys: Vec<_> = inner.persisted.device_sync.revisions.iter().filter(|(_, r)| r.version.device_id == device_id).map(|(k, _)| k.clone()).collect();
            for key in keys {
                inner.persisted.device_sync.clock = inner.persisted.device_sync.clock.saturating_add(1);
                let version = device_sync::RecordVersion { counter: inner.persisted.device_sync.clock, device_id: own_id.clone() };
                inner.persisted.device_sync.revisions.get_mut(&key).unwrap().version = version;
            }
            if let Err(error) = self.save_inner(&mut inner) { inner.persisted = checkpoint; return Err(error.to_string()); }
            inner.device_received.remove(&device_id);
            inner.device_pending_snapshots.remove(&device_id);
            refresh_device_readiness(&mut inner);
            build_snapshot(&inner)
        };
        self.publish_device_state(true);
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    pub(super) fn handle_device_caught_up(&self) {
        let (next, dismissed, snapshot, rooms_changed, dnd_changed) = {
            let mut inner = self.inner.lock().unwrap();
            let checkpoint = inner.clone();
            inner.device_barrier = true;
            refresh_device_readiness(&mut inner);
            let (next, dismissed, rooms_changed, dnd_changed) = apply_ready_device_records(&mut inner);
            if self.save_transaction(&mut inner, checkpoint).is_err() { return; }
            (next, dismissed, build_snapshot(&inner), rooms_changed, dnd_changed)
        };
        if rooms_changed { self.reconfigure_sync_transport(); }
        if rooms_changed || dnd_changed || snapshot.device_sync.ready { self.publish_all_room_states(); }
        if dismissed { let _ = self.events_tx.send(ServiceEvent::PopupDismissed); }
        if let Some(next) = next { let _ = self.events_tx.send(ServiceEvent::PopupTriggered(next)); }
        self.emit_state_changed(snapshot);
    }

    pub(super) fn handle_device_snapshot(&self, snapshot: DeviceWireSnapshot) {
        let (next, dismissed, app, rooms_changed, publish_rooms) = {
            let mut inner = self.inner.lock().unwrap();
            if snapshot.user_id != inner.persisted.device_sync.user_id || snapshot.device_id == inner.persisted.profile.device_id || inner.persisted.device_sync.removed_members.contains_key(&snapshot.device_id) { return; }
            let checkpoint = inner.clone();
            let sender = snapshot.device_id.clone();
            let rooms_before=contact_rooms(&inner.persisted);
            device_sync::merge_membership(&mut inner.persisted, &snapshot);
            if inner.persisted.device_sync.removed {
                inner.devices_ready = false;
                inner.device_barrier = false;
                inner.device_membership_confirmed = false;
                inner.device_pending_snapshots.clear();
                inner.device_received.clear();
                inner.active_popup = None;
                inner.persisted.pending_popups.clear();
                inner.persisted.deferred_once_reminders.clear();
                inner.persisted.open_notification = None;
                let _ = self.save_inner(&mut inner);
                (None, true, build_snapshot(&inner), true, false)
            } else {
                let was_ready = inner.devices_ready;
                if !snapshot.membership_only && snapshot.members.iter().any(|m| m.id == inner.persisted.profile.device_id) && snapshot.records.iter().any(|r| matches!(r.value, Some(device_sync::DeviceValue::Profile(_)))) {
                    inner.device_membership_confirmed = true;
                }
                inner.device_received.insert(sender.clone());
                if !snapshot.membership_only { inner.device_pending_snapshots.insert(sender, snapshot); }
                refresh_device_readiness(&mut inner);
                let paused = was_ready && !inner.devices_ready;
                if paused { defer_sync_popup(&mut inner); }
                let (next, dismissed, rooms_changed, dnd_changed) = apply_ready_device_records(&mut inner);
                let revocations = (inner.persisted.device_sync.removed_members != checkpoint.persisted.device_sync.removed_members
                    || inner.persisted.revoked_pairings != checkpoint.persisted.revoked_pairings).then(||
                    (inner.persisted.device_sync.removed_members.clone(), inner.persisted.revoked_pairings.clone()));
                if self.save_transaction(&mut inner, checkpoint).is_err() {
                    // Ordinary records roll back; an authenticated revocation
                    // must remain fail-closed even while storage is unavailable.
                    if let Some((removed, revoked)) = revocations {
                        inner.persisted.device_sync.members.retain(|id, _| !removed.contains_key(id));
                        inner.persisted.device_sync.removed_members = removed;
                        inner.persisted.revoked_pairings = revoked;
                        device_sync::purge_revoked_contacts(&mut inner.persisted);
                        super::pairing::clear_orphaned_active(&mut inner);
                        inner.devices_ready = false;
                        inner.device_barrier = false;
                        defer_sync_popup(&mut inner);
                        drop(inner);
                        self.reconfigure_sync_transport();
                        let _ = self.events_tx.send(ServiceEvent::PopupDismissed);
                    }
                    return;
                }
                (next, dismissed || paused, build_snapshot(&inner), rooms_changed || rooms_before!=contact_rooms(&inner.persisted), dnd_changed || (!was_ready && inner.devices_ready))
            }
        };
        if rooms_changed { self.reconfigure_sync_transport(); }
        if rooms_changed || publish_rooms { self.publish_all_room_states(); }
        if dismissed { let _ = self.events_tx.send(ServiceEvent::PopupDismissed); }
        if let Some(next) = next { let _ = self.events_tx.send(ServiceEvent::PopupTriggered(next)); }
        self.emit_state_changed(app);
    }

}

fn checked_device_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 40 || name.chars().any(char::is_control) {
        return Err("invalid_device_name".into());
    }
    Ok(name.into())
}

fn update_local_member(state: &mut PersistedState, name: String) {
    state.device_sync.device_name = name.clone();
    if !state.device_sync.pairing_code.is_empty() && !state.device_sync.removed {
        let updated_at_ms = state.device_sync.members.get(&state.profile.device_id).map_or(0, |m| m.updated_at_ms.saturating_add(1)).max(Utc::now().timestamp_millis());
        state.device_sync.members.insert(state.profile.device_id.clone(), LinkedDevice {
            id: state.profile.device_id.clone(), name, updated_at_ms,
        });
    }
}

fn contact_rooms(state: &PersistedState) -> Vec<(String, String)> {
    let mut out: Vec<_> = state.contacts.iter().filter(|c| !c.is_self && !c.pairing_secret.is_empty())
        .map(|c| (c.id.clone(), c.pairing_secret.clone())).collect();
    out.extend(state.revoked_pairings.iter().map(|(room,secret)|(format!("{}{room}",crate::sync::REVOKED_PAIRING_PREFIX),secret.clone())));
    // A friend code adopted from another computer moves the request inbox.
    out.push((crate::sync::CONTACT_INBOX.into(), state.profile.friend_code.clone()));
    out.sort(); out
}

pub(super) fn own_contact_event(inner: &InnerState, event: &WireLiveEvent) -> bool {
    let (user, device) = match event {
        WireLiveEvent::InstantPing { sender_user_id, sender_device_id, .. } |
        WireLiveEvent::ProfileUpdated { sender_user_id, sender_device_id, .. } => (sender_user_id, Some(sender_device_id)),
        WireLiveEvent::Ack { sender_user_id, .. } | WireLiveEvent::Snooze { sender_user_id, .. } => (sender_user_id, None),
    };
    user.as_deref() == Some(inner.persisted.device_sync.user_id.as_str()) ||
        device.map_or(false, |id| inner.persisted.device_sync.members.contains_key(id))
}

fn refresh_device_readiness(inner: &mut InnerState) {
    // The broker echo follows both retained subscriptions. Apply any available
    // snapshots before presenting notifications, even when a legacy peer's last
    // retained packet was only a membership hello.
    inner.devices_ready = membership_ready(inner);
}

fn membership_ready(inner: &InnerState) -> bool {
    !inner.persisted.device_sync.removed && inner.device_barrier && (!inner.persisted.device_sync.joining || inner.device_membership_confirmed) &&
        inner.persisted.device_sync.members.keys().all(|id| *id == inner.persisted.profile.device_id || inner.device_received.contains(id))
}

pub(super) fn defer_active_popup(inner: &mut InnerState) {
    if let Some(active) = inner.active_popup.take() {
        if active.source_kind.is_update_notice() {
            super::updates::hold_update_notice(inner, active);
        } else if !active.is_preview && !inner.persisted.pending_popups.iter().any(|p| device_sync::popup_key(p) == device_sync::popup_key(&active)) {
            inner.persisted.pending_popups.insert(0, active);
            limit_pending_popups(&mut inner.persisted, true);
        }
    }
}

/// Contact and device catch-up only guard synchronized notifications.
pub(super) fn defer_sync_popup(inner: &mut InnerState) {
    if !inner.active_popup.as_ref().is_some_and(|popup| popup.source_kind.is_update_notice()) {
        defer_active_popup(inner);
    }
}

pub(super) fn put_receipt(state: &mut PersistedState, popup: &PopupPayload, status: ReceiptStatus, until: Option<i64>) {
    if popup.is_preview { return; }
    let key = device_sync::popup_key(popup);
    if state.notification_receipts.iter().any(|r| device_sync::receipt_key(&r.source_kind, &r.ref_id, r.occurrence_key.as_deref()) == key && r.status == ReceiptStatus::Acknowledged) { return; }
    state.notification_receipts.retain(|r| device_sync::receipt_key(&r.source_kind, &r.ref_id, r.occurrence_key.as_deref()) != key);
    state.notification_receipts.push(NotificationReceipt {
        ref_id: popup.id.clone(), source_kind: popup.source_kind.clone(), occurrence_key: popup.occurrence_key.clone(),
        status, timestamp_ms: Utc::now().timestamp_millis(), snoozed_until_ms: until,
    });
}

pub(super) fn merge_peer_receipt(state: &mut PersistedState, receipt: NotificationReceipt) -> bool {
    // A legacy reminder Ack lacks an occurrence and cannot acknowledge every future day.
    if receipt.source_kind == PopupSourceKind::ScheduledReminder && receipt.occurrence_key.is_none() { return false; }
    let key = device_sync::receipt_key(&receipt.source_kind, &receipt.ref_id, receipt.occurrence_key.as_deref());
    if let Some(old) = state.notification_receipts.iter().find(|r| device_sync::receipt_key(&r.source_kind, &r.ref_id, r.occurrence_key.as_deref()) == key) {
        if old.status == ReceiptStatus::Acknowledged || (receipt.status == old.status && receipt.snoozed_until_ms == old.snoozed_until_ms) || (receipt.status != ReceiptStatus::Acknowledged && old.timestamp_ms >= receipt.timestamp_ms) { return false; }
    }
    state.notification_receipts.retain(|r| device_sync::receipt_key(&r.source_kind, &r.ref_id, r.occurrence_key.as_deref()) != key);
    state.notification_receipts.push(receipt);
    true
}

pub(super) fn receipt_blocks(state: &PersistedState, popup: &PopupPayload, now_ms: i64) -> bool {
    if popup.is_preview { return false; }
    device_sync::find_receipt(state, popup).map_or(false, |r| r.status == ReceiptStatus::Acknowledged || r.snoozed_until_ms.map_or(false, |until| until > now_ms))
}

pub(super) fn apply_snooze_on_delivery(state: &mut PersistedState, popup: &mut PopupPayload, now_ms: i64) {
    let Some(until) = device_sync::find_receipt(state, popup).and_then(|receipt| receipt.snoozed_until_ms)
        .filter(|until| *until <= now_ms) else { return; };

    // A queued original can outlive an offline peer's entire snooze. Use
    // the current receipt even when the payload predates the peer's action.
    if !popup.is_snooze_followup {
        popup.header_label = match popup.source_kind {
            PopupSourceKind::ScheduledReminder => "定时提醒 · 稍后提醒".into(),
            PopupSourceKind::InstantPing => popup_header_for_ping(&popup.sender_name, popup.reply_to_message.as_deref(), true),
            _ => return,
        };
        popup.is_snooze_followup = true;
    }
    state.delivered_snoozes.insert(device_sync::popup_key(popup), until);
}

fn is_outgoing_popup(state: &PersistedState, popup: &PopupPayload) -> bool {
    if popup.is_preview { return false; }
    match popup.source_kind {
        PopupSourceKind::InstantPing => state.instant_pings.iter().any(|ping| ping.id == popup.id && ping.direction == MessageDirection::Outgoing),
        PopupSourceKind::ScheduledReminder => state.reminders.iter().any(|reminder| reminder.id == popup.id && reminder.direction == MessageDirection::Outgoing),
        PopupSourceKind::ContactRequest | PopupSourceKind::ContactAccepted
        | PopupSourceKind::UpdateAvailable | PopupSourceKind::UpdateReady => false,
    }
}

pub(super) fn clear_outgoing_snoozes(state: &mut PersistedState) {
    for ping in state.instant_pings.iter_mut().filter(|ping| ping.direction == MessageDirection::Outgoing) {
        ping.snoozed_until_ms = None;
    }
    for reminder in state.reminders.iter_mut().filter(|reminder| reminder.direction == MessageDirection::Outgoing) {
        reminder.snoozed_until_ms = None;
    }
    let mut pending = std::mem::take(&mut state.pending_popups);
    pending.retain(|popup| !is_outgoing_popup(state, popup));
    state.pending_popups = pending;
}

/// Applies receipts before message replay, scheduler ticks, or queue promotion.
pub(super) fn reconcile_receipts(inner: &mut InnerState, now_ms: i64) -> bool {
    super::contact_requests::prune_handled_requests(&mut inner.persisted);
    clear_outgoing_snoozes(&mut inner.persisted);
    let state = &mut inner.persisted;
    let pings: HashMap<_, _> = state.instant_pings.iter().enumerate().map(|(index, p)| (p.id.clone(), index)).collect();
    let reminders: HashMap<_, _> = state.reminders.iter().enumerate().map(|(index, r)| (r.id.clone(), index)).collect();
    for reminder in &mut state.reminders { reminder.snoozed_until_ms = None; }
    for receipt in &state.notification_receipts {
        let ack = receipt.status == ReceiptStatus::Acknowledged;
        let key = device_sync::receipt_key(&receipt.source_kind, &receipt.ref_id, receipt.occurrence_key.as_deref());
        let until = receipt.snoozed_until_ms.filter(|until| state.delivered_snoozes.get(&key) != Some(until));
        match receipt.source_kind {
            PopupSourceKind::InstantPing => {
                if let Some(index) = pings.get(&receipt.ref_id) {
                    let p = &mut state.instant_pings[*index];
                    if ack {
                        p.acknowledged_at_ms = Some(receipt.timestamp_ms);
                        p.snoozed_until_ms = None;
                        state.deferred_overflow_pings.remove(&receipt.ref_id);
                    }
                    else if p.direction != MessageDirection::Outgoing && p.acknowledged_at_ms.is_none() {
                        // A retained receipt must not re-arm a former contact's notification.
                        p.snoozed_until_ms = until.filter(|_| state.contacts.iter().any(|c| c.id == p.target_contact_id));
                    }
                }
            }
            PopupSourceKind::ScheduledReminder => {
                if let Some(index) = reminders.get(&receipt.ref_id) {
                    let r = &mut state.reminders[*index];
                    if !ack && r.direction == MessageDirection::Outgoing { continue; }
                    if let Some(slot) = &receipt.occurrence_key {
                        if !schedule_contains_occurrence(&r.schedule, slot) { continue; }
                        if r.last_fired_slot.as_ref().map_or(true, |old| slot >= old) {
                            r.last_fired_slot = Some(slot.clone());
                        }
                        if let Some(until) = until.filter(|_| !ack) {
                            r.snoozed_until_ms = Some(r.snoozed_until_ms.map_or(until, |old| old.min(until)));
                        }
                        if matches!(r.schedule, ScheduleRule::Once { .. }) { r.enabled = false; }
                    }
                }
            }
            // Friend-request and update notices never create receipts.
            PopupSourceKind::ContactRequest | PopupSourceKind::ContactAccepted
            | PopupSourceKind::UpdateAvailable | PopupSourceKind::UpdateReady => {}
        }
    }
    // A request accepted / ignored on another computer, or withdrawn, closes its notice here.
    let blocked: HashSet<_> = state.notification_receipts.iter()
        .filter(|receipt| receipt.status == ReceiptStatus::Acknowledged || receipt.snoozed_until_ms.is_some_and(|until| until > now_ms))
        .map(|receipt| device_sync::receipt_key(&receipt.source_kind, &receipt.ref_id, receipt.occurrence_key.as_deref())).collect();
    let stale = |state: &PersistedState, popup: &PopupPayload| {
        if popup.is_preview { return false; }
        if blocked.contains(&device_sync::popup_key(popup)) { return true; }
        match popup.source_kind {
            PopupSourceKind::ContactRequest => !state.contact_requests.iter().any(|request| request.id == popup.id),
            PopupSourceKind::ScheduledReminder => reminders.get(&popup.id).map_or(true, |index| {
                let reminder = &state.reminders[*index];
                (matches!(reminder.schedule, ScheduleRule::Daily { .. }) && !reminder.enabled)
                    || popup.occurrence_key.as_deref().is_some_and(|slot| !schedule_contains_occurrence(&reminder.schedule, slot))
            }),
            _ => false,
        }
    };
    let dismissed = inner.active_popup.as_ref().is_some_and(|p| is_outgoing_popup(&inner.persisted, p) || stale(&inner.persisted, p));
    if dismissed { inner.active_popup = None; }
    let state = &mut inner.persisted;
    let mut pending = std::mem::take(&mut state.pending_popups);
    pending.retain_mut(|popup| {
        if stale(state, popup) { return false; }
        if !popup.is_preview && popup.source_kind == PopupSourceKind::ScheduledReminder {
            if let Some(index) = reminders.get(&popup.id) {
                popup.message.clone_from(&state.reminders[*index].title);
            }
        }
        true
    });
    state.pending_popups = pending;
    state.deferred_once_reminders.retain(|entry| {
        let Some(index) = reminders.get(&entry.reminder_id) else { return false; };
        let reminder = &state.reminders[*index];
        reminder.direction != MessageDirection::Outgoing && matches!(reminder.schedule, ScheduleRule::Once { .. })
            && schedule_contains_occurrence(&reminder.schedule, &entry.occurrence)
            && !blocked.contains(&device_sync::receipt_key(&PopupSourceKind::ScheduledReminder, &entry.reminder_id, Some(&entry.occurrence)))
    });
    if let Some(active) = inner.active_popup.as_mut() { active.queued_remaining = pending_popup_count(&inner.persisted); }
    dismissed
}

pub(super) fn due_reminder_snoozes(inner: &InnerState, now_ms: i64) -> Vec<PopupPayload> {
    let state = &inner.persisted;
    let mut ready = state.notification_receipts.iter().filter(|receipt| receipt.source_kind == PopupSourceKind::ScheduledReminder
        && receipt.status == ReceiptStatus::Snoozed && receipt.snoozed_until_ms.is_some_and(|until| until <= now_ms)).peekable();
    if ready.peek().is_none() { return Vec::new(); }
    let reminders: HashMap<_, _> = state.reminders.iter().map(|reminder| (reminder.id.as_str(), reminder)).collect();
    let presented: HashSet<_> = inner.active_popup.iter().chain(state.pending_popups.iter())
        .filter(|popup| !popup.is_preview && popup.source_kind == PopupSourceKind::ScheduledReminder)
        .map(device_sync::popup_key).collect();
    ready.filter_map(|receipt| {
        let reminder = reminders.get(receipt.ref_id.as_str())?;
        let slot = receipt.occurrence_key.as_deref()?;
        let is_daily = matches!(reminder.schedule, ScheduleRule::Daily { .. });
        if reminder.direction == MessageDirection::Outgoing || (is_daily && !reminder.enabled)
            || !schedule_contains_occurrence(&reminder.schedule, slot) { return None; }
        let key = device_sync::receipt_key(&receipt.source_kind, &receipt.ref_id, Some(slot));
        if presented.contains(&key) || state.delivered_snoozes.get(&key) == receipt.snoozed_until_ms.as_ref() { return None; }
        if state.deferred_once_reminders.iter().any(|entry| entry.reminder_id == reminder.id && entry.occurrence == slot) { return None; }
        Some(scheduled_popup(reminder, slot.into(), now_ms, true, state.preferences.auto_expand_popup))
    }).collect()
}

pub(super) fn recover_unread_pings(inner: &mut InnerState) {
    let mut unread: Vec<_> = inner.persisted.instant_pings.iter().filter(|p| inner.persisted.contacts.iter().any(|c|c.id==p.target_contact_id) && p.direction != MessageDirection::Outgoing && p.acknowledged_at_ms.is_none() &&
        !inner.persisted.seen_remote_ping_ids.contains(&p.id)).cloned().collect();
    unread.sort_by_key(|p| p.created_at_ms);
    for p in unread {
        inner.persisted.seen_remote_ping_ids.push(p.id.clone());
        let popup = popup_for_unread_ping(&p, inner.persisted.preferences.auto_expand_popup);
        // Recovery is queued first, then promoted only after the subscription/receipt barrier.
        if !receipt_blocks(&inner.persisted, &popup, Utc::now().timestamp_millis()) &&
            !inner.persisted.pending_popups.iter().any(|p| device_sync::popup_key(p) == device_sync::popup_key(&popup)) &&
            !inner.active_popup.as_ref().map_or(false, |p| device_sync::popup_key(p) == device_sync::popup_key(&popup)) {
            if inner.persisted.pending_popups.len() < MAX_PENDING_POPUPS {
                inner.persisted.deferred_overflow_pings.remove(&p.id);
                inner.persisted.pending_popups.push(popup);
            } else {
                inner.persisted.deferred_overflow_pings.insert(p.id);
            }
        }
    }
}

fn popup_for_unread_ping(ping: &InstantPing, auto_expand: bool) -> PopupPayload {
    PopupPayload {
        id: ping.id.clone(), occurrence_key: None, source_kind: PopupSourceKind::InstantPing,
        header_label: popup_header_for_ping(&ping.sender_name, ping.reply_to_message.as_deref(), false),
        message: ping.content.clone(), avatar_id: ping.sender_avatar_id.clone(), custom_avatar_url: ping.sender_custom_avatar_url.clone(),
        sender_name: ping.sender_name.clone(), created_at_ms: ping.created_at_ms,
        is_snooze_followup: false, origin_contact_id: Some(ping.target_contact_id.clone()), auto_expand,
        is_preview: false, is_default_preview: false, queued_remaining: 0, is_daily_reminder: false, relation: None,
        reply_to_message: ping.reply_to_message.clone(),
    }
}

pub(super) fn next_overflow_ping(inner: &InnerState, now_ms: i64) -> Option<PopupPayload> {
    let state = &inner.persisted;
    if state.deferred_overflow_pings.is_empty() { return None; }
    state.instant_pings.iter().rev().filter(|ping| {
        ping.direction != MessageDirection::Outgoing && ping.acknowledged_at_ms.is_none()
            && state.deferred_overflow_pings.contains(&ping.id) && state.contacts.iter().any(|contact| contact.id == ping.target_contact_id)
    }).find_map(|ping| {
        let mut popup = popup_for_unread_ping(ping, state.preferences.auto_expand_popup);
        if !can_present_popup(inner, &popup) || receipt_blocks(state, &popup, now_ms) { return None; }
        if device_sync::find_receipt(state, &popup).and_then(|receipt| receipt.snoozed_until_ms).is_some() {
            popup.is_snooze_followup = true;
            popup.header_label = popup_header_for_ping(&popup.sender_name, popup.reply_to_message.as_deref(), true);
        }
        Some(popup)
    })
}

fn restore_popup_reply_quote(popup: &mut PopupPayload, pings: &[InstantPing]) {
    if popup.is_preview || popup.source_kind != PopupSourceKind::InstantPing || popup.reply_to_message.is_some() { return; }
    let reply = pings.iter().find(|ping| ping.id == popup.id && ping.content == popup.message)
        .and_then(|ping| sanitize_reply_message(ping.reply_to_message.clone()));
    if let Some(reply) = reply {
        popup.header_label = popup_header_for_ping(&popup.sender_name, Some(&reply), popup.is_snooze_followup);
        popup.reply_to_message = Some(reply);
    }
}

fn apply_ready_device_records(inner: &mut InnerState) -> (Option<PopupPayload>, bool, bool, bool) {
    if inner.persisted.device_sync.removed { return (None, false, false, false); }
    let rooms_before = contact_rooms(&inner.persisted);
    let dnd_before = inner.persisted.preferences.dnd_enabled;
    let scopes_before = inner.persisted.reminder_scope_tombstones.clone();
    if inner.devices_ready {
        for (_, snapshot) in std::mem::take(&mut inner.device_pending_snapshots) {
            device_sync::merge_snapshot(&mut inner.persisted, snapshot);
        }
        if let Some(active) = inner.active_popup.as_mut().filter(|popup| !popup.is_preview) {
            if let Some(id) = notification_target_contact_id(&inner.persisted, active) {
                active.origin_contact_id = Some(id.into());
            }
        }
        for popup in inner.persisted.pending_popups.iter_mut().chain(inner.active_popup.iter_mut()) {
            restore_popup_reply_quote(popup, &inner.persisted.instant_pings);
        }
    }
    let room_state_changed = dnd_before != inner.persisted.preferences.dnd_enabled || scopes_before != inner.persisted.reminder_scope_tombstones;
    device_sync::purge_revoked_contacts(&mut inner.persisted);
    let dismissed = super::pairing::clear_orphaned_active(inner) | reconcile_receipts(inner, Utc::now().timestamp_millis());
    recover_unread_pings(inner);
    let rooms_changed = rooms_before != contact_rooms(&inner.persisted);
    if rooms_changed { inner.devices_ready = false; defer_sync_popup(inner); }
    let next = pop_next_pending_popup(inner, Utc::now().timestamp_millis());
    (next, dismissed || rooms_changed, rooms_changed, room_state_changed)
}
