//! Same-user devices use a separate encrypted room. Per-record revisions and durable
//! notification receipts make snapshot replay independent of arrival order.
use crate::crypto::derive_room_keys;
use crate::domain::*;
use crate::sync::RoomSubscription;
use crate::validation::{is_animated_avatar, valid_animated_avatar, valid_custom_avatar};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const DEVICE_ROOM_CONTACT: &str = "__my_devices__";
// Give record metadata and the encrypted envelope room under the 8 MiB MQTT packet cap.
const MAX_DEVICE_AVATAR_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct RecordVersion {
    pub counter: u64,
    pub device_id: String,
}

pub type ReminderScopeTombstones = BTreeMap<String, BTreeMap<String, RecordVersion>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordRevision {
    pub version: RecordVersion,
    /// None is an explicit deletion, never an omitted item in a snapshot.
    pub digest: Option<String>,
    #[serde(default)]
    pub contact_scope: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkedDevice {
    pub id: String,
    pub name: String,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceSyncState {
    pub user_id: String,
    pub pairing_code: String,
    pub device_name: String,
    pub joining: bool,
    pub clock: u64,
    pub members: BTreeMap<String, LinkedDevice>,
    pub revisions: BTreeMap<String, RecordRevision>,
    pub removed_members: BTreeMap<String, RecordVersion>,
    pub removed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceSyncView {
    pub enabled: bool,
    pub user_id: String,
    pub device_name: String,
    pub devices: Vec<LinkedDevice>,
    pub ready: bool,
    pub joining: bool,
    pub removed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptStatus { Acknowledged, Snoozed }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationReceipt {
    pub ref_id: String,
    pub source_kind: PopupSourceKind,
    /// Scheduled wall-clock slot; each date/time of a recurring reminder is independent.
    pub occurrence_key: Option<String>,
    pub status: ReceiptStatus,
    pub timestamp_ms: i64,
    pub snoozed_until_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedProfile {
    pub display_name: String,
    pub avatar_id: String,
    pub custom_avatar_url: Option<String>,
    /// Do Not Disturb is the only preference shared by the same user's devices.
    /// Optional so older devices ignore it and their profile records keep local DND.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dnd_enabled: Option<bool>,
    /// One friend code per user, so a request reaches every computer of the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friend_code: Option<String>,
    /// Synced with friend_code as one record inside the encrypted own-device room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friend_identity_secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceReminder {
    pub reminder: Reminder,
    pub peer_version: Option<RecordVersion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum DeviceValue {
    Profile(SharedProfile),
    Contact(Contact),
    Reminder(DeviceReminder),
    Ping(InstantPing),
    History(HistoryEntry),
    Receipt(NotificationReceipt),
}

impl DeviceValue {
    fn avatar_mut(&mut self) -> Option<&mut Option<String>> {
        match self {
            Self::Profile(value) => Some(&mut value.custom_avatar_url),
            Self::Contact(value) => Some(&mut value.custom_avatar_url),
            Self::Reminder(value) => Some(&mut value.reminder.sender_custom_avatar_url),
            Self::Ping(value) => Some(&mut value.sender_custom_avatar_url),
            Self::History(_) | Self::Receipt(_) => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRecord {
    pub key: String,
    pub version: RecordVersion,
    pub value: Option<DeviceValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceWireSnapshot {
    pub user_id: String,
    pub device_id: String,
    pub device_name: String,
    pub members: Vec<LinkedDevice>,
    pub records: Vec<DeviceRecord>,
    /// GIF data URL mapped to the records that use it. Older clients ignore the map and
    /// apply all record metadata with their preset avatars.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub animated_avatars: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub static_avatars: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub removed_members: BTreeMap<String, RecordVersion>,
    #[serde(default)]
    pub membership_only: bool,
    #[serde(default)]
    pub revoked_pairings: BTreeMap<String, String>,
    #[serde(default)]
    pub handled_contact_requests: Vec<String>,
    #[serde(default)]
    pub request_withdrawals: BTreeMap<String,String>,
    #[serde(default)]
    pub secure_request_controls: BTreeMap<String, StoredRequestControl>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reminder_scope_tombstones: ReminderScopeTombstones,
}

pub fn generate_device_code() -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    let hex = hex::encode_upper(bytes);
    format!("DP-MY-{}", hex.as_bytes().chunks(4)
        .map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-"))
}

pub fn normalize_device_code(code: &str) -> Result<String, String> {
    let code = code.trim().to_ascii_uppercase();
    let tail = code.strip_prefix("DP-MY-").ok_or("invalid_device_code")?;
    let hex: String = tail.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("invalid_device_code".into());
    }
    Ok(format!("DP-MY-{}", hex.as_bytes().chunks(4)
        .map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-")))
}

pub fn device_room(state: &PersistedState) -> Option<RoomSubscription> {
    if state.device_sync.pairing_code.is_empty() || state.device_sync.removed { return None; }
    let keys = derive_room_keys(&format!("DearPing:my-devices:v1:{}", state.device_sync.pairing_code)).ok()?;
    Some(RoomSubscription { contact_id: DEVICE_ROOM_CONTACT.into(), room_id: keys.room_id, enc_key: keys.enc_key })
}

pub fn receipt_key(kind: &PopupSourceKind, id: &str, occurrence: Option<&str>) -> String {
    let kind = match kind {
        PopupSourceKind::InstantPing => "ping", PopupSourceKind::ScheduledReminder => "reminder",
        PopupSourceKind::ContactRequest => "contact_request", PopupSourceKind::ContactAccepted => "contact_accepted",
        PopupSourceKind::UpdateAvailable => "update_available", PopupSourceKind::UpdateReady => "update_ready",
    };
    // JSON keeps identifiers and occurrence boundaries unambiguous.
    format!("receipt:{}", serde_json::to_string(&(kind, id, occurrence)).unwrap())
}

pub fn popup_key(popup: &PopupPayload) -> String {
    receipt_key(&popup.source_kind, &popup.id, popup.occurrence_key.as_deref())
}

pub fn find_receipt<'a>(state: &'a PersistedState, popup: &PopupPayload) -> Option<&'a NotificationReceipt> {
    let key = popup_key(popup);
    state.notification_receipts.iter().find(|r| receipt_key(&r.source_kind, &r.ref_id, r.occurrence_key.as_deref()) == key)
}

pub fn value_key(value: &DeviceValue) -> String {
    match value {
        DeviceValue::Profile(_) => "profile".into(),
        DeviceValue::Contact(v) => format!("contact:{}", v.id),
        DeviceValue::Reminder(v) => format!("reminder:{}", v.reminder.id),
        DeviceValue::Ping(v) => format!("ping:{}", v.id),
        DeviceValue::History(v) => format!("history:{}", v.id),
        DeviceValue::Receipt(v) => receipt_key(&v.source_kind, &v.ref_id, v.occurrence_key.as_deref()),
    }
}

fn digest(value: &DeviceValue) -> String {
    hex::encode(Sha256::digest(serde_json::to_vec(value).unwrap()))
}

fn remember_reminder_scope_tombstone(
    tombstones: &mut ReminderScopeTombstones, contact_id: &str, reminder_id: &str, version: &RecordVersion,
) -> bool {
    let old = tombstones.entry(contact_id.to_owned()).or_default().entry(reminder_id.to_owned()).or_default();
    if *old >= *version { return false; }
    *old = version.clone();
    true
}

fn record_scope_change(state: &mut PersistedState, key: &str, next_scope: Option<&str>, version: &RecordVersion) {
    let Some(reminder_id) = key.strip_prefix("reminder:") else { return; };
    let Some(next_scope) = next_scope else { return; };
    let previous = state.device_sync.revisions.get(key).and_then(|revision| revision.contact_scope.as_deref());
    if let Some(previous) = previous.filter(|previous| *previous != next_scope && *previous != "self") {
        remember_reminder_scope_tombstone(&mut state.reminder_scope_tombstones, previous, reminder_id, version);
    }
}

fn matches_legacy_reply_projection(value: &DeviceValue, previous_digest: &str, animated_avatar: Option<&str>) -> bool {
    let DeviceValue::Ping(ping) = value else { return false; };
    if ping.reply_to_id.is_none() && ping.reply_to_message.is_none() { return false; }
    let mut ping = ping.clone();
    ping.reply_to_id = None;
    ping.reply_to_message = None;
    if let Some(avatar) = animated_avatar {
        let mut ping_with_avatar = ping.clone();
        ping_with_avatar.sender_custom_avatar_url = Some(avatar.into());
        if digest(&DeviceValue::Ping(ping_with_avatar)) == previous_digest { return true; }
    }
    digest(&DeviceValue::Ping(ping)) == previous_digest
}

fn values(state: &PersistedState) -> BTreeMap<String, DeviceValue> {
    let mut out = BTreeMap::new();
    let mut add = |v: DeviceValue| { out.insert(value_key(&v), v); };
    add(DeviceValue::Profile(SharedProfile { display_name: state.profile.display_name.clone(),
        avatar_id: state.profile.avatar_id.clone(), custom_avatar_url: state.profile.custom_avatar_url.clone(),
        dnd_enabled: Some(state.preferences.dnd_enabled),
        friend_code: Some(state.profile.friend_code.clone()).filter(|c| !c.is_empty()),
        friend_identity_secret: Some(state.friend_identity_secret.clone()).filter(|s| !s.is_empty()) }));
    for v in &state.contacts { if !v.is_self { add(DeviceValue::Contact(v.clone())); } }
    for v in &state.reminders {
        let mut v = v.clone();
        // Delivery is local. Processing is synchronized only by occurrence receipts.
        if matches!(v.schedule, ScheduleRule::Once { .. }) && v.last_fired_slot.is_some() { v.enabled = true; }
        v.last_fired_slot = None;
        v.snoozed_until_ms = None;
        let peer_version = state.peer_reminder_versions.get(&format!("{}:{}", v.target_contact_id, v.id)).cloned();
        add(DeviceValue::Reminder(DeviceReminder { reminder: v, peer_version }));
    }
    for v in &state.instant_pings {
        let mut v = v.clone();
        v.acknowledged_at_ms = None;
        v.snoozed_until_ms = None;
        add(DeviceValue::Ping(v));
    }
    for v in &state.history { add(DeviceValue::History(v.clone())); }
    for v in &state.notification_receipts { add(DeviceValue::Receipt(v.clone())); }
    out
}

/// Called before saving mutations, also when not paired so later enrollment preserves opt-outs/read receipts.
pub fn capture_changes(state: &mut PersistedState) {
    if state.device_sync.joining || state.device_sync.removed { return; }
    let current = values(state);
    let mut changed: Vec<(String, Option<String>)> = current.iter().filter_map(|(key, value)| {
        let hash = digest(value);
        if state.device_sync.revisions.get(key).and_then(|r| r.digest.as_ref()) == Some(&hash) { None }
        else { Some((key.clone(), Some(hash))) }
    }).collect();
    for (key, rev) in &state.device_sync.revisions {
        if rev.digest.is_some() && !current.contains_key(key) { changed.push((key.clone(), None)); }
    }
    for (key, hash) in changed {
        let contact_scope = match current.get(&key) {
            Some(DeviceValue::Reminder(r)) => Some(r.reminder.target_contact_id.clone()),
            _ => state.device_sync.revisions.get(&key).and_then(|r| r.contact_scope.clone()),
        };
        state.device_sync.clock = state.device_sync.clock.saturating_add(1).max(chrono::Utc::now().timestamp_millis() as u64);
        let version = RecordVersion { counter: state.device_sync.clock, device_id: state.profile.device_id.clone() };
        record_scope_change(state, &key, contact_scope.as_deref(), &version);
        state.device_sync.revisions.insert(key, RecordRevision {
            version, digest: hash, contact_scope });
    }
}

pub fn wire_snapshot(state: &PersistedState) -> Option<DeviceWireSnapshot> {
    device_room(state)?;
    let mut current = values(state);
    let mut records: Vec<_> = if state.device_sync.joining { Vec::new() } else {
        state.device_sync.revisions.iter().map(|(key, rev)| DeviceRecord {
            key: key.clone(), version: rev.version.clone(),
            value: if rev.digest.is_some() { current.remove(key) } else { None },
        }).collect()
    };
    let (animated_avatars, static_avatars) = pack_avatars(&mut records);
    Some(DeviceWireSnapshot {
        user_id: state.device_sync.user_id.clone(), device_id: state.profile.device_id.clone(),
        device_name: state.device_sync.device_name.clone(),
        members: state.device_sync.members.values().cloned().collect(), records, animated_avatars, static_avatars,
        removed_members: state.device_sync.removed_members.clone(),
        membership_only: state.device_sync.joining,
        revoked_pairings: state.revoked_pairings.clone(),
        handled_contact_requests: state.handled_contact_requests.clone(),
        request_withdrawals: state.request_withdrawals.clone(),
        secure_request_controls: state.secure_request_controls.clone(),
        reminder_scope_tombstones: state.reminder_scope_tombstones.clone(),
    })
}

fn pack_avatars(records: &mut [DeviceRecord]) -> (BTreeMap<String, Vec<String>>, BTreeMap<String, Vec<String>>) {
    let mut animated = BTreeMap::<String, Vec<String>>::new();
    let mut still = BTreeMap::<String, Vec<String>>::new();
    let mut bytes = 0;
    let mut pack = |record: &mut DeviceRecord| {
        let Some(avatar) = record.value.as_mut().and_then(DeviceValue::avatar_mut) else { return; };
        let Some(data) = avatar.as_deref() else { return; };
        let is_animated = is_animated_avatar(data);
        // Legacy peers still render the profile's static avatar directly.
        if !is_animated && record.key == "profile" { bytes += data.len(); return; }
        let assets = if is_animated { &mut animated } else { &mut still };
        let data = avatar.take().unwrap();
        if let Some(keys) = assets.get_mut(&data) {
            keys.push(record.key.clone());
        } else if bytes + data.len() <= MAX_DEVICE_AVATAR_BYTES {
            bytes += data.len();
            assets.insert(data, vec![record.key.clone()]);
        }
    };
    // Current avatars take priority. Old records still sync when the attachment budget is used up.
    if let Some(profile) = records.iter_mut().find(|record| record.key == "profile") {
        pack(profile);
    }
    for contact in records.iter_mut().filter(|record| record.key.starts_with("contact:")) {
        pack(contact);
    }
    for record in records.iter_mut().filter(|r| r.key != "profile" && !r.key.starts_with("contact:")) {
        pack(record);
    }
    (animated, still)
}

pub fn view(state: &PersistedState, ready: bool) -> DeviceSyncView {
    DeviceSyncView { enabled: !state.device_sync.pairing_code.is_empty() && !state.device_sync.removed, user_id: state.device_sync.user_id.clone(),
        device_name: state.device_sync.device_name.clone(), devices: if state.device_sync.removed { Vec::new() } else { state.device_sync.members.values().cloned().collect() },
        ready: ready && !state.device_sync.removed, joining: state.device_sync.joining, removed: state.device_sync.removed }
}

fn apply_value(state: &mut PersistedState, value: DeviceValue) {
    match value {
        DeviceValue::Profile(v) => {
            state.profile.display_name = v.display_name;
            state.profile.avatar_id = v.avatar_id;
            state.profile.custom_avatar_url = v.custom_avatar_url;
            if let Some(dnd) = v.dnd_enabled { state.preferences.dnd_enabled = dnd; }
            if let (Some(code), Some(secret)) = (v.friend_code.as_deref(), v.friend_identity_secret.as_deref()) {
                if let Ok(identity) = crate::friend_crypto::Identity::from_secret_hex(secret) {
                    if crate::crypto::normalize_friend_code(code).as_deref() == Some(identity.friend_code().as_str()) {
                        state.profile.friend_code = identity.friend_code();
                        state.friend_identity_secret = identity.secret_hex();
                    }
                }
            }
            if let Some(c) = state.contacts.iter_mut().find(|c| c.is_self) {
                c.name = state.profile.display_name.clone(); c.avatar_id = state.profile.avatar_id.clone();
                c.custom_avatar_url = state.profile.custom_avatar_url.clone();
                c.remote_dnd_enabled = state.preferences.dnd_enabled;
            }
        }
        DeviceValue::Contact(mut v) => {
            if !v.is_self {
                if !sanitize_imported_contact(state, &mut v) { return; }
                state.contacts.retain(|c| c.id != v.id || c.is_self);
                state.contacts.push(v);
            }
        }
        DeviceValue::Reminder(record) => {
            let mut v = record.reminder;
            if let Some(version) = record.peer_version {
                let key = format!("{}:{}", v.target_contact_id, v.id);
                if state.peer_reminder_versions.get(&key).map_or(true, |old| version > *old) { state.peer_reminder_versions.insert(key, version); }
            }
            if let Some(old) = state.reminders.iter().find(|r| r.id == v.id && r.schedule == v.schedule && r.target_contact_id == v.target_contact_id) {
                v.last_fired_slot = old.last_fired_slot.clone(); v.snoozed_until_ms = old.snoozed_until_ms;
                if matches!(v.schedule, ScheduleRule::Once { .. }) && v.last_fired_slot.is_some() { v.enabled = false; }
            }
            state.reminders.retain(|r| r.id != v.id); state.reminders.push(v);
        }
        DeviceValue::Ping(mut v) => {
            if let Some(old) = state.instant_pings.iter().find(|p| p.id == v.id) {
                v.acknowledged_at_ms = old.acknowledged_at_ms; v.snoozed_until_ms = old.snoozed_until_ms;
            }
            state.instant_pings.retain(|p| p.id != v.id); state.instant_pings.push(v);
        }
        DeviceValue::History(v) => { state.history.retain(|h| h.id != v.id); state.history.push(v); }
        DeviceValue::Receipt(v) => {
            let key = receipt_key(&v.source_kind, &v.ref_id, v.occurrence_key.as_deref());
            state.notification_receipts.retain(|r| receipt_key(&r.source_kind, &r.ref_id, r.occurrence_key.as_deref()) != key);
            state.notification_receipts.push(v);
        }
    }
}

/// Older own devices must not reintroduce a public-secret request or a terminal request.
fn sanitize_imported_contact(state: &mut PersistedState, contact: &mut Contact) -> bool {
    let terminal_pending = contact.pending_request.as_ref().map_or(false, |pending| {
        state.handled_contact_requests.contains(&pending.request_id) || state.request_withdrawals.contains_key(&pending.request_id) ||
            state.secure_request_controls.contains_key(&pending.request_id)
    });
    // A stale request record cannot roll a locally established contact back to pending.
    if terminal_pending && state.contacts.iter().any(|local| local.id == contact.id && local.pending_request.is_none() && !local.pairing_secret.is_empty()) {
        return false;
    }
    let invalid_pending = contact.pending_request.as_ref().map_or(false, |pending| {
        pending.secure.as_ref().map_or(true, |secure| {
                let recipient_code = crate::friend_crypto::normalize_friend_code(&format!("DPF2-{}", secure.wire.recipient_public));
                let expected_code = crate::friend_crypto::normalize_friend_code(&pending.friend_code);
                recipient_code.is_none() || recipient_code != expected_code ||
                    crate::friend_crypto::restore_outgoing(&pending.request_id, secure)
                        .map_or(true, |credentials| credentials.room_secret != contact.pairing_secret)
        })
    });
    let legacy_room = contact.pairing_secret.starts_with("DP-REQ-");
    if !terminal_pending && !invalid_pending && !legacy_room { return true; }
    if invalid_pending || legacy_room {
        if let Ok(keys) = derive_room_keys(&contact.pairing_secret) {
            state.revoked_pairings.insert(keys.room_id, contact.pairing_secret.clone());
        }
    }
    if let Some(pending) = contact.pending_request.take() {
        if !state.handled_contact_requests.contains(&pending.request_id) {
            state.handled_contact_requests.push(pending.request_id.clone());
        }
        if crate::friend_crypto::normalize_friend_code(&pending.friend_code).is_some() {
            state.request_withdrawals.insert(pending.request_id, pending.friend_code);
        }
    }
    contact.pairing_secret.clear();
    contact.request_approval = None;
    contact.avatar_synced = false;
    true
}

fn delete_value(state: &mut PersistedState, key: &str) {
    if let Some(id) = key.strip_prefix("contact:") { state.contacts.retain(|v| v.is_self || v.id != id); }
    if let Some(id) = key.strip_prefix("reminder:") { state.reminders.retain(|v| v.id != id); }
    if let Some(id) = key.strip_prefix("ping:") { state.instant_pings.retain(|v| v.id != id); }
    if let Some(id) = key.strip_prefix("history:") { state.history.retain(|v| v.id != id); }
    // Receipt tombstones are deliberately not supported: an old device may still replay this message.
}

fn remap_contact_references(state: &mut PersistedState, previous: &str, replacement: &str) {
    for reminder in state.reminders.iter_mut().filter(|r| r.target_contact_id == previous) {
        reminder.target_contact_id = replacement.into();
    }
    for ping in state.instant_pings.iter_mut().filter(|p| p.target_contact_id == previous) {
        ping.target_contact_id = replacement.into();
    }
    for popup in state.pending_popups.iter_mut().chain(state.open_notification.iter_mut()) {
        if popup.origin_contact_id.as_deref() == Some(previous) { popup.origin_contact_id = Some(replacement.into()); }
    }
    for revision in state.device_sync.revisions.values_mut() {
        if revision.contact_scope.as_deref() == Some(previous) { revision.contact_scope = Some(replacement.into()); }
    }
    if let Some(tombstones) = state.reminder_scope_tombstones.remove(previous) {
        for (reminder_id, version) in tombstones {
            remember_reminder_scope_tombstone(&mut state.reminder_scope_tombstones, replacement, &reminder_id, &version);
        }
    }
    let prefix = format!("{previous}:");
    let versions = std::mem::take(&mut state.peer_reminder_versions);
    for (key, version) in versions {
        let key = key.strip_prefix(&prefix).map(|id| format!("{replacement}:{id}")).unwrap_or(key);
        let current = state.peer_reminder_versions.entry(key).or_default();
        if version > *current { *current = version; }
    }
}

pub(crate) fn coalesce_paired_contacts(state: &mut PersistedState) -> bool {
    let mut canonical_by_secret: BTreeMap<String, String> = BTreeMap::new();
    for contact in state.contacts.iter().filter(|c| !c.is_self && c.pending_request.is_none() && !c.pairing_secret.trim().is_empty()) {
        let canonical = canonical_by_secret.entry(contact.pairing_secret.clone()).or_insert_with(|| contact.id.clone());
        if contact.id == "partner-default" || (canonical != "partner-default" && contact.id < *canonical) {
            *canonical = contact.id.clone();
        }
    }
    let mut duplicates = Vec::new();
    state.contacts.retain(|contact| {
        if contact.is_self || contact.pending_request.is_some() { return true; }
        match canonical_by_secret.get(&contact.pairing_secret) {
            Some(canonical) if *canonical != contact.id => {
                duplicates.push((contact.clone(), canonical.clone()));
                false
            }
            _ => true,
        }
    });
    for (contact, canonical) in &duplicates {
        remap_contact_references(state, &contact.id, canonical);
        if let Some(kept) = state.contacts.iter_mut().find(|c| c.id == *canonical) {
            if !kept.name_is_remark && contact.name_is_remark { kept.set_remark(&contact.name); }
            if kept.request_approval.is_none() { kept.request_approval = contact.request_approval.clone(); }
        }
    }
    !duplicates.is_empty()
}

/// Per-record merge, explicit tombstones, and terminal acknowledgements. No blanket snapshot replacement.
pub fn merge_snapshot(state: &mut PersistedState, snapshot: DeviceWireSnapshot) -> bool {
    if snapshot.user_id != state.device_sync.user_id || snapshot.device_id == state.profile.device_id || state.device_sync.removed || state.device_sync.removed_members.contains_key(&snapshot.device_id) { return false; }
    let mut changed = merge_membership(state, &snapshot);
    if state.device_sync.removed || state.device_sync.removed_members.contains_key(&snapshot.device_id) { return changed; }
    let establishes_identity = snapshot.records.iter().any(|r| matches!(r.value, Some(DeviceValue::Profile(_))));
    let confirms_membership = snapshot.members.iter().any(|m| m.id == state.profile.device_id);
    for (contact_id, reminders) in &snapshot.reminder_scope_tombstones {
        for (reminder_id, version) in reminders {
            if !state.device_sync.removed_members.contains_key(&version.device_id) {
                state.device_sync.clock = state.device_sync.clock.max(version.counter);
                changed |= remember_reminder_scope_tombstone(&mut state.reminder_scope_tombstones, contact_id, reminder_id, version);
            }
        }
    }
    // Two joining devices cannot establish an identity by exchanging empty hello packets.
    // Preserve an existing computer's distinct pre-link contact if a default contact ID collides.
    if state.device_sync.joining && establishes_identity {
        for record in &snapshot.records {
            if let Some(DeviceValue::Contact(remote)) = &record.value {
                if let Some(local) = state.contacts.iter_mut().find(|c| !c.is_self && c.id == remote.id && !c.pairing_secret.is_empty() && c.pairing_secret != remote.pairing_secret) {
                    let old_id = local.id.clone();
                    let new_id = uuid::Uuid::new_v4().to_string();
                    local.id = new_id.clone();
                    remap_contact_references(state, &old_id, &new_id);
                }
            }
        }
    }
    // The first computer to coalesce a duplicate publishes the losing ID as a
    // contact tombstone. Preserve unpublished local references on another
    // computer by identifying its replacement before applying that tombstone.
    for tombstone in snapshot.records.iter().filter(|record| record.value.is_none()) {
        let Some(old_id) = tombstone.key.strip_prefix("contact:") else { continue; };
        let Some(old) = state.contacts.iter().find(|c| c.id == old_id && !c.is_self && !c.pairing_secret.is_empty()) else { continue; };
        if state.device_sync.removed_members.contains_key(&tombstone.version.device_id)
            || state.device_sync.revisions.get(&tombstone.key).is_some_and(|revision| revision.version >= tombstone.version)
            || derive_room_keys(&old.pairing_secret).is_ok_and(|room| state.revoked_pairings.contains_key(&room.room_id)) { continue; }
        let replacement = snapshot.records.iter().find_map(|record| {
            let Some(DeviceValue::Contact(contact)) = &record.value else { return None; };
            (!contact.is_self && contact.pending_request.is_none() && contact.id != old_id && contact.pairing_secret == old.pairing_secret
                && !state.device_sync.removed_members.contains_key(&record.version.device_id)).then(|| contact.id.clone())
        });
        if let Some(replacement) = replacement { remap_contact_references(state, old_id, &replacement); }
    }
    let avatars_by_record: BTreeMap<_, _> = snapshot.animated_avatars.iter()
        .filter(|(avatar, _)| valid_animated_avatar(avatar))
        .chain(snapshot.static_avatars.iter().filter(|(avatar, _)| !is_animated_avatar(avatar) && valid_custom_avatar(&Some((*avatar).clone()))))
        .flat_map(|(avatar, keys)| keys.iter().map(move |key| (key.as_str(), avatar)))
        .collect();
    for mut record in snapshot.records {
        // History removal is terminal for an immutable entry ID, including when
        // a stale device assigns a newer counter to an old row.
        if record.key.starts_with("history:") && record.value.is_some() && state.device_sync.revisions.get(&record.key).map_or(false, |old|old.digest.is_none()) { continue; }
        if record.value.as_mut().and_then(DeviceValue::avatar_mut).is_some_and(|avatar| !valid_custom_avatar(avatar)) { continue; }
        if state.device_sync.removed_members.contains_key(&record.version.device_id) { continue; }
        if record.key == "profile" && record.value.is_none() { continue; }
        if let Some(value) = &record.value { if value_key(value) != record.key { continue; } }
        else if !["contact:", "reminder:", "ping:", "history:"].iter().any(|p| record.key.starts_with(p)) { continue; }
        state.device_sync.clock = state.device_sync.clock.max(record.version.counter);
        let existing_receipt = state.notification_receipts.iter().find(|r| receipt_key(&r.source_kind, &r.ref_id, r.occurrence_key.as_deref()) == record.key);
        let incoming_ack = matches!(&record.value, Some(DeviceValue::Receipt(r)) if r.status == ReceiptStatus::Acknowledged);
        let incoming_history_delete=record.key.starts_with("history:") && record.value.is_none();
        let existing_ack = existing_receipt.map_or(false, |r| r.status == ReceiptStatus::Acknowledged);
        if existing_ack && !incoming_ack { continue; }
        let previous = state.device_sync.revisions.get(&record.key);
        let newer = previous.is_none_or(|r| state.device_sync.removed_members.contains_key(&r.version.device_id) || record.version > r.version);
        let attachment = avatars_by_record.get(record.key.as_str()).filter(|_| {
            record.value.as_mut().and_then(DeviceValue::avatar_mut).is_some_and(|avatar| avatar.is_none())
        });
        // An older device can forward the preset-avatar projection first. The original
        // attachment can fill that exact record later without overriding newer edits.
        let recover_attachment = attachment.is_some() && previous.is_some_and(|old| {
            old.version == record.version && old.digest.as_ref().is_some_and(|hash| {
                record.value.as_ref().is_some_and(|value| digest(value) == *hash)
            })
        });
        // A legacy relay can also drop the reply fields without changing the
        // originating revision. Accept only an exact projection of that revision.
        let recover_reply = !newer && previous.is_some_and(|old| {
            old.version == record.version && old.digest.as_ref().is_some_and(|hash| {
                record.value.as_ref().is_some_and(|value| matches_legacy_reply_projection(value, hash, attachment.map(|data| data.as_str())))
            })
        });
        if !newer && !recover_attachment && !recover_reply && !(incoming_ack && !existing_ack) && !incoming_history_delete { continue; }
        if let (Some(avatar), Some(data)) = (record.value.as_mut().and_then(DeviceValue::avatar_mut), attachment) {
            *avatar = Some((*data).to_string());
        }
        let hash = record.value.as_ref().map(digest);
        let contact_scope = match &record.value {
            Some(DeviceValue::Reminder(r)) => Some(r.reminder.target_contact_id.clone()),
            _ => state.device_sync.revisions.get(&record.key).and_then(|r| r.contact_scope.clone()),
        };
        record_scope_change(state, &record.key, contact_scope.as_deref(), &record.version);
        if let Some(value) = record.value { apply_value(state, value); } else { delete_value(state, &record.key); }
        state.device_sync.revisions.insert(record.key, RecordRevision { version: record.version, digest: hash, contact_scope });
        changed = true;
    }
    if establishes_identity && confirms_membership { state.device_sync.joining = false; }
    state.instant_pings.sort_by_key(|p| std::cmp::Reverse(p.created_at_ms));
    state.history.sort_by_key(|h| std::cmp::Reverse(h.timestamp_ms));
    changed |= coalesce_paired_contacts(state);
    changed |= purge_revoked_contacts(state);
    changed
}

/// Apply persistent member removals before any message or reminder records.
pub fn merge_membership(state: &mut PersistedState, snapshot: &DeviceWireSnapshot) -> bool {
    if snapshot.user_id != state.device_sync.user_id || snapshot.device_id == state.profile.device_id || state.device_sync.removed || state.device_sync.removed_members.contains_key(&snapshot.device_id) { return false; }
    let mut changed = false;
    for id in &snapshot.handled_contact_requests {
        if id.len()<=64 && id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-') && !state.handled_contact_requests.contains(id) {state.handled_contact_requests.push(id.clone());changed=true;}
    }
    for (id,code) in &snapshot.request_withdrawals {
        if id.len()<=64 && id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-') {
            if let Some(code)=crate::crypto::normalize_friend_code(code) {if !state.request_withdrawals.contains_key(id) {state.request_withdrawals.insert(id.clone(),code);changed=true;}}
        }
    }
    for (id, control) in &snapshot.secure_request_controls {
        let friend_code = crate::friend_crypto::normalize_friend_code(&control.friend_code);
        let recipient_code = crate::friend_crypto::normalize_friend_code(&format!("DPF2-{}", control.request.recipient_public));
        if (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') &&
            control.control.request_id == *id && control.control.v == 2 && control.request.v == 2 &&
            control.control.kind == crate::friend_crypto::ControlKind::Withdrawn &&
            friend_code.is_some() && friend_code == recipient_code &&
            !state.secure_request_controls.contains_key(id) {
            state.secure_request_controls.insert(id.clone(), control.clone());
            changed = true;
        }
    }

    for (room_id, secret) in &snapshot.revoked_pairings {
        if !state.revoked_pairings.contains_key(room_id) && derive_room_keys(secret).map_or(false, |keys| keys.room_id == *room_id) {
            state.revoked_pairings.insert(room_id.clone(), secret.clone()); changed = true;
        }
    }
    for (id, version) in &snapshot.removed_members {
        if state.device_sync.removed_members.get(id).map_or(true, |old| version > old) {
            state.device_sync.removed_members.insert(id.clone(), version.clone());
            state.device_sync.clock = state.device_sync.clock.max(version.counter);
            changed = true;
        }
    }
    state.device_sync.members.retain(|id, _| !state.device_sync.removed_members.contains_key(id));
    if state.device_sync.removed_members.contains_key(&state.profile.device_id) {
        state.device_sync.removed = true;
        state.device_sync.joining = false;
        return true;
    }
    for member in &snapshot.members {
        if member.id == state.profile.device_id || state.device_sync.removed_members.contains_key(&member.id) { continue; }
        if state.device_sync.members.get(&member.id).map_or(true, |m| member.updated_at_ms > m.updated_at_ms) {
            state.device_sync.members.insert(member.id.clone(), member.clone()); changed = true;
        }
    }
    if !state.device_sync.members.contains_key(&snapshot.device_id) && !state.device_sync.removed_members.contains_key(&snapshot.device_id) {
        state.device_sync.members.insert(snapshot.device_id.clone(), LinkedDevice {
            id: snapshot.device_id.clone(), name: snapshot.device_name.clone(), updated_at_ms: 0 }); changed = true;
    }
    changed
}

/// A revoked room can never be restored by a retained contact/reminder snapshot.
pub(crate) fn purge_revoked_contacts(state: &mut PersistedState) -> bool {
    let before=(state.contacts.len(),state.reminders.len(),state.pending_popups.len(),state.deferred_once_reminders.len(),state.open_notification.is_some());
    state.contacts.retain(|c| c.is_self || !derive_room_keys(&c.pairing_secret).map_or(false,|keys|state.revoked_pairings.contains_key(&keys.room_id)));
    let contacts:std::collections::HashSet<_>=state.contacts.iter().map(|c|c.id.clone()).collect();
    // A late record can contain a reminder without its deleted contact. Cleaning
    // only contacts removed in this packet would let that work reappear later.
    state.reminders.retain(|r| contacts.contains(&r.target_contact_id));
    let reminders:std::collections::HashSet<_>=state.reminders.iter().map(|r|r.id.clone()).collect();
    let valid_popup=|p:&PopupPayload| p.origin_contact_id.as_ref().map_or(true,|id|contacts.contains(id)) &&
        (p.source_kind!=PopupSourceKind::ScheduledReminder || reminders.contains(&p.id));
    state.pending_popups.retain(&valid_popup);
    state.deferred_once_reminders.retain(|entry| reminders.contains(&entry.reminder_id));
    if state.open_notification.as_ref().map_or(false,|p|!valid_popup(p)) {state.open_notification=None;}
    // Keep message history, but retire local delivery work for an unpaired contact.
    let mut retired = false;
    for ping in &mut state.instant_pings {
        if !contacts.contains(&ping.target_contact_id) {
            retired |= ping.snoozed_until_ms.take().is_some();
            retired |= state.deferred_overflow_pings.remove(&ping.id);
        }
    }
    retired || before!=(state.contacts.len(),state.reminders.len(),state.pending_popups.len(),state.deferred_once_reminders.len(),state.open_notification.is_some())
}

#[cfg(test)]
mod secure_friend_tests {
    use super::*;
    use crate::friend_crypto::{create_request, restore_outgoing, Identity};

    fn profile(identity: &Identity) -> SharedProfile {
        SharedProfile {
            display_name: "Updated name".into(), avatar_id: "boy_sunny".into(), custom_avatar_url: None,
            dnd_enabled: Some(true), friend_code: Some(identity.friend_code()), friend_identity_secret: Some(identity.secret_hex()),
        }
    }

    fn pending_contact(state: &PersistedState) -> Contact {
        let recipient = Identity::generate(); let id = uuid::Uuid::new_v4().to_string();
        let (secure, _) = create_request(&recipient.friend_code(), &id, b"{}").unwrap();
        let credentials = restore_outgoing(&id, &secure).unwrap();
        let mut contact = state.contacts.iter().find(|c| !c.is_self).unwrap().clone();
        contact.pairing_secret = credentials.room_secret;
        contact.pending_request = Some(OutgoingContactRequest { request_id: id, friend_code: recipient.friend_code(), sent_at_ms: 1, secure: Some(secure) });
        contact
    }

    #[test]
    fn own_profile_updates_adopt_only_a_matching_friend_code_and_private_key() {
        let mut state = PersistedState::new_default(); let remote = Identity::generate();
        let original = (state.profile.friend_code.clone(), state.friend_identity_secret.clone());
        let mut keyless = profile(&remote); keyless.friend_identity_secret = None;
        apply_value(&mut state, DeviceValue::Profile(keyless));
        assert_eq!((state.profile.friend_code.clone(), state.friend_identity_secret.clone()), original);
        assert_eq!(state.profile.display_name, "Updated name"); assert!(state.preferences.dnd_enabled);
        let mut mismatched = profile(&remote); mismatched.friend_identity_secret = Some(Identity::generate().secret_hex());
        apply_value(&mut state, DeviceValue::Profile(mismatched));
        assert_eq!((state.profile.friend_code.clone(), state.friend_identity_secret.clone()), original);
        apply_value(&mut state, DeviceValue::Profile(profile(&remote)));
        assert_eq!((state.profile.friend_code, state.friend_identity_secret), (remote.friend_code(), remote.secret_hex()));
    }

    #[test]
    fn valid_secure_pending_contacts_survive_own_device_import() {
        let mut state = PersistedState::new_default(); let contact = pending_contact(&state);
        let secret = contact.pairing_secret.clone();
        apply_value(&mut state, DeviceValue::Contact(contact));
        let imported = state.contacts.iter().find(|c| !c.is_self).unwrap();
        assert_eq!(imported.pairing_secret, secret); assert!(imported.pending_request.as_ref().unwrap().secure.is_some());
    }

    #[test]
    fn old_request_contacts_are_unpaired_and_cannot_revive_a_public_room() {
        let mut state = PersistedState::new_default(); let mut contact = pending_contact(&state);
        let id = contact.pending_request.as_ref().unwrap().request_id.clone();
        contact.pairing_secret = "DP-REQ-LEGACY-LOCAL-FIXTURE".into();
        contact.pending_request.as_mut().unwrap().secure = None;
        let old_room = derive_room_keys(&contact.pairing_secret).unwrap().room_id;
        apply_value(&mut state, DeviceValue::Contact(contact.clone()));
        let imported = state.contacts.iter().find(|c| c.id == contact.id).unwrap();
        assert_eq!(imported.name, contact.name); assert!(imported.pairing_secret.is_empty()); assert!(imported.pending_request.is_none());
        assert!(state.revoked_pairings.contains_key(&old_room)); assert!(state.handled_contact_requests.contains(&id));
        // A pre-fix approved record has no pending field; it still contains the public room key.
        contact.pending_request = None;
        apply_value(&mut state, DeviceValue::Contact(contact.clone()));
        assert!(state.contacts.iter().find(|c| c.id == contact.id).unwrap().pairing_secret.is_empty());
    }

    #[test]
    fn terminal_pending_import_does_not_revoke_or_replace_the_approved_contact() {
        let mut state = PersistedState::new_default(); let pending = pending_contact(&state);
        let request = pending.pending_request.as_ref().unwrap().clone();
        let room = derive_room_keys(&pending.pairing_secret).unwrap().room_id;
        let mut approved = pending.clone(); approved.pending_request = None;
        state.contacts.retain(|c| c.id != approved.id); state.contacts.push(approved.clone());
        let secure = request.secure.as_ref().unwrap();
        let credentials = restore_outgoing(&request.request_id, secure).unwrap();
        state.secure_request_controls.insert(request.request_id, StoredRequestControl {
            friend_code: request.friend_code, request: secure.wire.clone(),
            control: crate::friend_crypto::create_control(&credentials, crate::friend_crypto::ControlKind::Withdrawn).unwrap(),
        });
        apply_value(&mut state, DeviceValue::Contact(pending));
        let local = state.contacts.iter().find(|c| c.id == approved.id).unwrap();
        assert_eq!(local.pairing_secret, approved.pairing_secret); assert!(local.pending_request.is_none());
        assert!(!state.revoked_pairings.contains_key(&room));
    }

    #[test]
    fn terminal_and_stale_pending_in_one_snapshot_cannot_reactivate_the_request() {
        let mut state = PersistedState::new_default();
        state.device_sync.user_id = "same-user".into();
        let pending = pending_contact(&state); let request = pending.pending_request.as_ref().unwrap();
        let secure = request.secure.as_ref().unwrap();
        let credentials = restore_outgoing(&request.request_id, secure).unwrap();
        let terminal = StoredRequestControl { friend_code: request.friend_code.clone(), request: secure.wire.clone(),
            control: crate::friend_crypto::create_control(&credentials, crate::friend_crypto::ControlKind::Withdrawn).unwrap() };
        let mut controls = BTreeMap::new(); controls.insert(request.request_id.clone(), terminal.clone());
        let mut malformed = terminal; malformed.control.request_id = "different-request".into();
        controls.insert("malformed-control".into(), malformed);
        let snapshot = DeviceWireSnapshot {
            user_id: state.device_sync.user_id.clone(), device_id: "other-computer".into(), device_name: "Other".into(),
            members: vec![], records: vec![DeviceRecord { key: format!("contact:{}", pending.id),
                version: RecordVersion { counter: 1, device_id: "other-computer".into() }, value: Some(DeviceValue::Contact(pending.clone())) }],
            animated_avatars: BTreeMap::new(), static_avatars: BTreeMap::new(), removed_members: BTreeMap::new(), membership_only: false, revoked_pairings: BTreeMap::new(),
            handled_contact_requests: vec![], request_withdrawals: BTreeMap::new(), secure_request_controls: controls, reminder_scope_tombstones: BTreeMap::new(),
        };
        assert!(merge_snapshot(&mut state, snapshot));
        let imported = state.contacts.iter().find(|c| c.id == pending.id).unwrap();
        assert!(imported.pending_request.is_none() && imported.pairing_secret.is_empty());
        assert!(state.handled_contact_requests.contains(&request.request_id));
        assert!(state.secure_request_controls.contains_key(&request.request_id));
        assert!(!state.secure_request_controls.contains_key("malformed-control"));
        assert!(!state.revoked_pairings.contains_key(&derive_room_keys(&pending.pairing_secret).unwrap().room_id));
    }

    #[test]
    fn legacy_json_loads_without_new_private_fields() {
        let mut json = serde_json::to_value(PersistedState::new_default()).unwrap();
        json.as_object_mut().unwrap().remove("friend_identity_secret");
        json.as_object_mut().unwrap().remove("secure_request_controls");
        for contact in json["contacts"].as_array_mut().unwrap() { contact.as_object_mut().unwrap().remove("request_approval"); }
        let loaded: PersistedState = serde_json::from_value(json).unwrap();
        assert!(loaded.friend_identity_secret.is_empty()); assert!(loaded.secure_request_controls.is_empty());
    }

    #[test]
    fn device_gif_attachments_restore_after_legacy_record_projection() {
        const GIF: &str = "data:image/gif;base64,R0lGODdhAQABAIAAAAAAAP///ywAAAAAAQABAAACAkQBADs=";
        let mut sender = PersistedState::new_default();
        sender.device_sync.pairing_code = generate_device_code();
        sender.device_sync.user_id = "own-user".into();
        sender.profile.custom_avatar_url = Some(GIF.into());
        let contact = sender.contacts.iter_mut().find(|contact| !contact.is_self).unwrap();
        contact.custom_avatar_url = Some(GIF.into());
        capture_changes(&mut sender);
        let wire = wire_snapshot(&sender).unwrap();
        assert_eq!(wire.animated_avatars.len(), 1);
        assert_eq!(wire.animated_avatars[GIF], ["profile", "contact:partner-default"]);

        let mut projection = serde_json::to_value(&wire).unwrap();
        projection.as_object_mut().unwrap().remove("animated_avatars");
        let mut receiver = PersistedState::new_default();
        receiver.device_sync.user_id = sender.device_sync.user_id.clone();
        assert!(merge_snapshot(&mut receiver, serde_json::from_value(projection).unwrap()));
        assert!(receiver.profile.custom_avatar_url.is_none());
        assert!(merge_snapshot(&mut receiver, wire));
        assert_eq!(receiver.profile.custom_avatar_url.as_deref(), Some(GIF));
        assert_eq!(receiver.contacts.iter().find(|contact| !contact.is_self).unwrap().custom_avatar_url.as_deref(), Some(GIF));
    }

    #[test]
    fn repeated_static_avatars_share_an_attachment_and_keep_legacy_profile_avatar() {
        const PNG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aK9sAAAAASUVORK5CYII=";
        let mut sender = PersistedState::new_default();
        sender.device_sync.user_id = "avatar-household".into();
        sender.device_sync.pairing_code = generate_device_code();
        sender.profile.custom_avatar_url = Some(PNG.into());
        for number in 0..20 {
            sender.instant_pings.push(InstantPing {
                id: format!("ping-{number:02}"), content: "Shared static avatar".into(),
                sender_device_id: sender.profile.device_id.clone(), sender_name: "Sender".into(), sender_avatar_id: "boy_beanie".into(),
                sender_custom_avatar_url: Some(PNG.into()), target_contact_id: "self".into(), target_name: "Self".into(),
                direction: MessageDirection::SelfOnly, created_at_ms: number, acknowledged_at_ms: None,
                snoozed_until_ms: None, reply_to_id: None, reply_to_message: None,
            });
        }
        capture_changes(&mut sender);
        let full = wire_snapshot(&sender).unwrap();
        assert_eq!(full.static_avatars[PNG].len(), 20);
        assert_eq!(serde_json::to_string(&full).unwrap().matches(PNG).count(), 2);
        let mut legacy = full.clone();
        legacy.static_avatars.clear();
        let mut receiver = PersistedState::new_default();
        receiver.device_sync.user_id = sender.device_sync.user_id;
        merge_snapshot(&mut receiver, legacy);
        assert_eq!(receiver.profile.custom_avatar_url.as_deref(), Some(PNG));
        assert!(receiver.instant_pings.iter().all(|ping| ping.sender_custom_avatar_url.is_none()));
        merge_snapshot(&mut receiver, full);
        assert!(receiver.instant_pings.iter().all(|ping| ping.sender_custom_avatar_url.as_deref() == Some(PNG)));
    }

    #[test]
    fn device_reply_metadata_recovers_after_an_equal_revision_legacy_projection() {
        const GIF: &str = "data:image/gif;base64,R0lGODdhAQABAIAAAAAAAP///ywAAAAAAQABAAACAkQBADs=";
        let mut sender = PersistedState::new_default();
        sender.device_sync.user_id = "own-user".into();
        sender.device_sync.pairing_code = generate_device_code();
        sender.instant_pings.push(InstantPing {
            id: "reply".into(), content: "Reply body".into(), sender_device_id: sender.profile.device_id.clone(),
            sender_name: "Sender".into(), sender_avatar_id: sender.profile.avatar_id.clone(), sender_custom_avatar_url: Some(GIF.into()),
            target_contact_id: "partner-default".into(), target_name: "Contact".into(), direction: MessageDirection::Outgoing,
            created_at_ms: 1000, acknowledged_at_ms: None, snoozed_until_ms: None,
            reply_to_id: Some("original".into()), reply_to_message: Some("Original message".into()),
        });
        capture_changes(&mut sender);
        let complete = wire_snapshot(&sender).unwrap();

        for legacy_keeps_gif in [false, true] {
            let mut legacy = complete.clone();
            if !legacy_keeps_gif { legacy.animated_avatars.clear(); }
            if let Some(DeviceValue::Ping(ping)) = legacy.records.iter_mut().find(|r| r.key == "ping:reply").unwrap().value.as_mut() {
                ping.reply_to_id = None;
                ping.reply_to_message = None;
            }
            let mut receiver = PersistedState::new_default();
            receiver.device_sync.user_id = sender.device_sync.user_id.clone();
            assert!(merge_snapshot(&mut receiver, legacy.clone()));
            assert!(receiver.instant_pings[0].reply_to_message.is_none());

            let mut unrelated = complete.clone();
            if let Some(DeviceValue::Ping(ping)) = unrelated.records.iter_mut().find(|r| r.key == "ping:reply").unwrap().value.as_mut() {
                ping.content = "Different body with the same revision".into();
            }
            merge_snapshot(&mut receiver, unrelated);
            assert_eq!(receiver.instant_pings[0].content, "Reply body");
            assert!(receiver.instant_pings[0].reply_to_message.is_none());

            assert!(merge_snapshot(&mut receiver, complete.clone()));
            merge_snapshot(&mut receiver, legacy);
            let ping = &receiver.instant_pings[0];
            assert_eq!(ping.reply_to_id.as_deref(), Some("original"));
            assert_eq!(ping.reply_to_message.as_deref(), Some("Original message"));
            assert_eq!(ping.sender_custom_avatar_url.as_deref(), Some(GIF));
        }
    }
}
