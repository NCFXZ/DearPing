use super::*;
use crate::device_sync::{self, DeviceWireSnapshot, LinkedDevice, NotificationReceipt, ReceiptStatus};
use crate::storage::StorageError;
use sha2::{Digest, Sha256};

impl DearPingService {
    pub(super) fn save_inner(&self, inner: &mut InnerState) -> Result<(), StorageError> {
        inner.persisted.open_notification = inner.active_popup.as_ref().filter(|p| !p.is_preview).cloned();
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
            inner.device_data_received.clear();
            inner.device_pending_snapshots.clear();
            inner.device_membership_confirmed = false;
            defer_active_popup(&mut inner);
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
            inner.device_data_received.clear();
            inner.device_pending_snapshots.clear();
            inner.device_membership_confirmed = false;
            // Still perform the transport preflight for a group containing
            // only this device. There are no remote receipts to wait for locally.
            let group = &inner.persisted.device_sync;
            let pause_popups = group.removed || group.joining || group.members.len() > 1;
            if pause_popups {
                defer_active_popup(&mut inner);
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
            inner.device_data_received.remove(&device_id);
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
        if rooms_changed || dnd_changed { self.publish_all_room_states(); }
        if dismissed { let _ = self.events_tx.send(ServiceEvent::PopupDismissed); }
        if let Some(next) = next { let _ = self.events_tx.send(ServiceEvent::PopupTriggered(next)); }
        self.emit_state_changed(snapshot);
    }

    pub(super) fn handle_device_snapshot(&self, snapshot: DeviceWireSnapshot) {
        let (next, dismissed, app, rooms_changed, dnd_changed) = {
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
                inner.device_data_received.clear();
                inner.active_popup = None;
                inner.persisted.pending_popups.clear();
                inner.persisted.open_notification = None;
                let _ = self.save_inner(&mut inner);
                (None, true, build_snapshot(&inner), true, false)
            } else {
                let was_ready = inner.devices_ready;
                if snapshot.members.iter().any(|m| m.id == inner.persisted.profile.device_id) && snapshot.records.iter().any(|r| matches!(r.value, Some(device_sync::DeviceValue::Profile(_)))) {
                    inner.device_membership_confirmed = true;
                }
                inner.device_received.insert(sender.clone());
                if snapshot.membership_only { inner.device_data_received.remove(&sender); }
                else { inner.device_data_received.insert(sender.clone()); inner.device_pending_snapshots.insert(sender, snapshot); }
                refresh_device_readiness(&mut inner);
                let paused = was_ready && !inner.devices_ready;
                if paused { defer_active_popup(&mut inner); }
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
                        defer_active_popup(&mut inner);
                        drop(inner);
                        self.reconfigure_sync_transport();
                        let _ = self.events_tx.send(ServiceEvent::PopupDismissed);
                    }
                    return;
                }
                (next, dismissed || paused, build_snapshot(&inner), rooms_changed || rooms_before!=contact_rooms(&inner.persisted), dnd_changed)
            }
        };
        if rooms_changed { self.reconfigure_sync_transport(); }
        if rooms_changed || dnd_changed { self.publish_all_room_states(); }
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
    inner.devices_ready = membership_ready(inner) && inner.persisted.device_sync.members.keys().all(|id| *id == inner.persisted.profile.device_id || inner.device_data_received.contains(id));
}

fn membership_ready(inner: &InnerState) -> bool {
    !inner.persisted.device_sync.removed && inner.device_barrier && (!inner.persisted.device_sync.joining || inner.device_membership_confirmed) &&
        inner.persisted.device_sync.members.keys().all(|id| *id == inner.persisted.profile.device_id || inner.device_received.contains(id))
}

pub(super) fn defer_active_popup(inner: &mut InnerState) {
    if let Some(active) = inner.active_popup.take() {
        if !active.is_preview && !inner.persisted.pending_popups.iter().any(|p| device_sync::popup_key(p) == device_sync::popup_key(&active)) {
            inner.persisted.pending_popups.insert(0, active);
        }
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

pub(super) fn remember_snooze_delivery(state: &mut PersistedState, popup: &PopupPayload) {
    if let Some(until) = device_sync::find_receipt(state, popup).and_then(|r| r.snoozed_until_ms) {
        if until <= Utc::now().timestamp_millis() { state.delivered_snoozes.insert(device_sync::popup_key(popup), until); }
    }
}

/// Applies receipts before message replay, scheduler ticks, or queue promotion.
pub(super) fn reconcile_receipts(inner: &mut InnerState, now_ms: i64) -> bool {
    super::contact_requests::prune_handled_requests(&mut inner.persisted);
    for receipt in inner.persisted.notification_receipts.clone() {
        let ack = receipt.status == ReceiptStatus::Acknowledged;
        let key = device_sync::receipt_key(&receipt.source_kind, &receipt.ref_id, receipt.occurrence_key.as_deref());
        let until = receipt.snoozed_until_ms.filter(|until| inner.persisted.delivered_snoozes.get(&key) != Some(until));
        match receipt.source_kind {
            PopupSourceKind::InstantPing => {
                if let Some(p) = inner.persisted.instant_pings.iter_mut().find(|p| p.id == receipt.ref_id) {
                    if ack { p.acknowledged_at_ms = Some(receipt.timestamp_ms); p.snoozed_until_ms = None; }
                    else if p.acknowledged_at_ms.is_none() { p.snoozed_until_ms = until; }
                }
            }
            PopupSourceKind::ScheduledReminder => {
                if let Some(r) = inner.persisted.reminders.iter_mut().find(|r| r.id == receipt.ref_id) {
                    if let Some(slot) = &receipt.occurrence_key {
                        if r.last_fired_slot.as_ref().map_or(true, |old| slot >= old) {
                            r.last_fired_slot = Some(slot.clone());
                            r.snoozed_until_ms = if ack { None } else { until };
                            if matches!(r.schedule, ScheduleRule::Once { .. }) { r.enabled = false; }
                        }
                    }
                }
            }
            // Friend-request notices never create receipts.
            PopupSourceKind::ContactRequest | PopupSourceKind::ContactAccepted => {}
        }
    }
    // A request accepted / ignored on another computer, or withdrawn, closes its notice here.
    let stale = |state: &PersistedState, p: &PopupPayload| receipt_blocks(state, p, now_ms) ||
        (p.source_kind == PopupSourceKind::ContactRequest && !state.contact_requests.iter().any(|r| r.id == p.id));
    let dismissed = inner.active_popup.as_ref().map_or(false, |p| stale(&inner.persisted, p));
    if dismissed { inner.active_popup = None; }
    let state = &inner.persisted;
    let keep: Vec<_> = state.pending_popups.iter().filter(|p| !stale(state, p) &&
        (p.source_kind != PopupSourceKind::ScheduledReminder || state.reminders.iter().any(|r| r.id == p.id)))
        .cloned().collect();
    inner.persisted.pending_popups = keep;
    if let Some(active) = inner.active_popup.as_mut() { active.queued_remaining = inner.persisted.pending_popups.len(); }
    dismissed
}

pub(super) fn recover_unread_pings(inner: &mut InnerState) {
    let mut unread: Vec<_> = inner.persisted.instant_pings.iter().filter(|p| inner.persisted.contacts.iter().any(|c|c.id==p.target_contact_id) && p.direction != MessageDirection::Outgoing && p.acknowledged_at_ms.is_none() &&
        !inner.persisted.seen_remote_ping_ids.contains(&p.id)).cloned().collect();
    unread.sort_by_key(|p| p.created_at_ms);
    for p in unread {
        inner.persisted.seen_remote_ping_ids.push(p.id.clone());
        let popup = PopupPayload {
            id: p.id, occurrence_key: None, source_kind: PopupSourceKind::InstantPing,
            header_label: format!("来自 {}", p.sender_name), message: p.content, avatar_id: p.sender_avatar_id,
            custom_avatar_url: p.sender_custom_avatar_url, sender_name: p.sender_name, created_at_ms: p.created_at_ms,
            is_snooze_followup: false, origin_contact_id: Some(p.target_contact_id), auto_expand: inner.persisted.preferences.auto_expand_popup,
            is_preview: false, is_default_preview: false, queued_remaining: 0, is_daily_reminder: false, relation: None,
        };
        // Recovery is queued first, then promoted only after the subscription/receipt barrier.
        if !receipt_blocks(&inner.persisted, &popup, Utc::now().timestamp_millis()) &&
            !inner.persisted.pending_popups.iter().any(|p| device_sync::popup_key(p) == device_sync::popup_key(&popup)) &&
            !inner.active_popup.as_ref().map_or(false, |p| device_sync::popup_key(p) == device_sync::popup_key(&popup)) {
            inner.persisted.pending_popups.push(popup);
        }
    }
}

fn apply_ready_device_records(inner: &mut InnerState) -> (Option<PopupPayload>, bool, bool, bool) {
    if inner.persisted.device_sync.removed { return (None, false, false, false); }
    let rooms_before = contact_rooms(&inner.persisted);
    let dnd_before = inner.persisted.preferences.dnd_enabled;
    if inner.devices_ready {
        for (_, snapshot) in std::mem::take(&mut inner.device_pending_snapshots) {
            device_sync::merge_snapshot(&mut inner.persisted, snapshot);
        }
    }
    let dnd_changed = dnd_before != inner.persisted.preferences.dnd_enabled;
    device_sync::purge_revoked_contacts(&mut inner.persisted);
    let dismissed = super::pairing::clear_orphaned_active(inner) | reconcile_receipts(inner, Utc::now().timestamp_millis());
    recover_unread_pings(inner);
    let rooms_changed = rooms_before != contact_rooms(&inner.persisted);
    if rooms_changed { inner.devices_ready = false; defer_active_popup(inner); }
    let next = pop_next_pending_popup(inner, Utc::now().timestamp_millis());
    (next, dismissed || rooms_changed, rooms_changed, dnd_changed)
}
