mod contact_requests;
mod updates;
pub use updates::{UpdateNoticeKind, UPDATE_REMINDER_DAYS};
mod devices;
mod pairing;
mod reminder_queue;
use reminder_queue::{limit_pending_popups, next_deferred_once, scheduled_popup};
#[cfg(test)]
mod devices_tests;
#[cfg(test)]
mod contact_requests_tests;
#[cfg(test)]
mod adversarial_tests;
#[cfg(test)]
mod runtime_tests;
use crate::device_sync::{self, ReceiptStatus};
use devices::{clear_outgoing_snoozes, put_receipt, receipt_blocks, reconcile_receipts, apply_snooze_on_delivery, recover_unread_pings};
use crate::crypto::{derive_room_keys, generate_pairing_code};
use crate::domain::{
    AppPreferences, AppStateSnapshot, Contact, CreateReminderInput, HistoryEntry, HistoryKind,
    HistoryStatus, InstantPing, MessageDirection, PatchContactInput, PatchReminderInput, PersistedState, PopupPayload, PopupSourceKind,
    PreferencesPatch, RelationKind, Reminder, ReminderView, ScheduleRule, SendInstantPingInput, SyncSettings,
    SyncStatusInfo, UpdateProfileInput, UpdateReminderInput, UpdateStatusInfo, UpsertContactInput,
    UNKNOWN_PEER_NAME,
};
use crate::scheduler::{
    check_reminder_slot_due, format_trigger_label, local_timezone_label, next_trigger_local,
    normalize_schedule_rule, schedule_contains_occurrence, validate_future_once, DueTrigger, SNOOZE_DURATION_MS,
};
use crate::storage::StateStore;
use crate::sync::{
    RoomSubscription, SyncInbound, SyncTransport, WireInstantPing, WireLiveEvent, WireReminder,
    WireStateSnapshot,
};
use chrono::{Local, TimeZone, Utc};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::broadcast;

const MAX_HISTORY_ITEMS: usize = 300;
const MAX_SEEN_PING_IDS: usize = 500;
const MAX_PENDING_POPUPS: usize = 50;
const MAX_SNAPSHOT_UNACKED_PINGS: usize = 30;
const MAX_REPLY_MESSAGE_CHARS: usize = 200;
// A peer with a badly skewed clock must not freeze nickname changes until that future date.
const MAX_NICKNAME_CLOCK_SKEW_MS: i64 = 5 * 60 * 1000;
const DAILY_REMINDER_BACKLOG_MAX_AGE_MS: i64 = 2 * 60 * 60 * 1000;

pub(super) fn sanitize_reply_id(raw: Option<String>) -> Option<String> {
    raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub(super) fn sanitize_reply_message(raw: Option<String>) -> Option<String> {
    let text = raw?;
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return None;
    }
    let truncated: String = normalized.chars().take(MAX_REPLY_MESSAGE_CHARS).collect();
    Some(truncated)
}

pub(super) fn popup_header_for_ping(
    sender_name: &str,
    reply_to_message: Option<&str>,
    is_snooze_followup: bool,
) -> String {
    match reply_to_message.map(str::trim).filter(|s| !s.is_empty()) {
        Some(original) if is_snooze_followup => format!("回复 {original} · 稍后提醒"),
        Some(original) => format!("回复 {original}"),
        None if is_snooze_followup => format!("来自 {sender_name} · 稍后提醒"),
        None => format!("来自 {sender_name}"),
    }
}

#[derive(Debug, Clone)]
pub enum ServiceEvent {
    StateChanged(AppStateSnapshot),
    PopupTriggered(PopupPayload),
    PopupDismissed,
}

#[derive(Clone)]
struct InnerState {
    persisted: PersistedState,
    sync_status: SyncStatusInfo,
    update_status: UpdateStatusInfo,
    active_popup: Option<PopupPayload>,
    /// One fresh queued arrival may replace a compact presentation on opt-in
    /// hosts. Requeued/presented notifications never create this runtime marker.
    latest_pending_arrival: Option<String>,
    /// Combined display privacy decision for this computer, including mirroring.
    runtime_suppressed: bool,
    devices_ready: bool,
    device_barrier: bool,
    device_received: HashSet<String>,
    last_device_published: Option<String>,
    last_requests_published: Option<String>,
    device_membership_confirmed: bool,
    device_pending_snapshots: std::collections::BTreeMap<String, device_sync::DeviceWireSnapshot>,
    contact_waiting: HashSet<String>,
    /// An update notice waiting for the island. Runtime only: the updater owns
    /// its answer, so a restart asks the updater again instead of replaying it.
    update_notice: Option<PopupPayload>,
}

pub struct DearPingService {
    store: Arc<dyn StateStore>,
    transport: Arc<dyn SyncTransport>,
    inner: Mutex<InnerState>,
    events_tx: broadcast::Sender<ServiceEvent>,
}

impl DearPingService {
    pub fn new(
        store: Arc<dyn StateStore>,
        transport: Arc<dyn SyncTransport>,
    ) -> Result<Self, String> {
        let mut persisted = store.load().map_err(|e| e.to_string())?;
        // Ensure a self contact always exists and stays aligned with profile name & DND state.
        if let Some(self_contact) = persisted.contacts.iter_mut().find(|c| c.is_self) {
            self_contact.remote_dnd_enabled = persisted.preferences.dnd_enabled;
            self_contact.avatar_synced = true;
        } else {
            persisted.contacts.insert(
                0,
                Contact {
                    id: "self".to_string(),
                    name: persisted.profile.display_name.clone(),
                    name_is_remark: true,
                    peer_nickname: None,
                    relation: RelationKind::SelfUser,
                    avatar_id: persisted.profile.avatar_id.clone(),
                    custom_avatar_url: persisted.profile.custom_avatar_url.clone(),
                    pairing_secret: String::new(),
                    is_self: true,
                    remote_dnd_enabled: persisted.preferences.dnd_enabled,
                    avatar_synced: true,
                    pending_request: None,
                    request_approval: None,
                },
            );
        }
        if persisted.device_sync.user_id.is_empty() { persisted.device_sync.user_id = persisted.profile.device_id.clone(); }
        persisted.preferences.quick_send_shortcut = match crate::shortcut::normalize_shortcut(&persisted.preferences.quick_send_shortcut) {
            Ok(normalized) => normalized,
            Err(_) => crate::shortcut::DEFAULT_QUICK_SEND_SHORTCUT.to_string(),
        };
        contact_requests::initialize_secure_identity(&mut persisted);
        if persisted.device_sync.device_name.is_empty() { persisted.device_sync.device_name = "我的电脑".into(); }
        if let Some(open) = persisted.open_notification.take() {
            if !open.is_preview && !persisted.pending_popups.iter().any(|p| device_sync::popup_key(p) == device_sync::popup_key(&open)) {
                persisted.pending_popups.insert(0, open);
            }
        }
        // Old queued reminders predate occurrence identities.
        for popup in &mut persisted.pending_popups {
            if popup.source_kind == PopupSourceKind::ScheduledReminder && popup.occurrence_key.is_none() {
                popup.occurrence_key = Local.timestamp_millis_opt(popup.created_at_ms).single().map(|d| d.format("%Y-%m-%d %H:%M").to_string());
            }
        }
        limit_pending_popups(&mut persisted, true);
        // Older versions allowed "resume" to mark an already processed once
        // reminder enabled without creating a new occurrence.
        for reminder in &mut persisted.reminders {
            if matches!(reminder.schedule, ScheduleRule::Once { .. }) && reminder.last_fired_slot.as_ref()
                .is_some_and(|slot| schedule_contains_occurrence(&reminder.schedule, slot)) {
                reminder.enabled = false;
            }
        }
        for ping in persisted.instant_pings.clone() {
            if let Some(timestamp_ms) = ping.acknowledged_at_ms {
                devices::merge_peer_receipt(&mut persisted, device_sync::NotificationReceipt {
                    ref_id: ping.id, source_kind: PopupSourceKind::InstantPing, occurrence_key: None,
                    status: ReceiptStatus::Acknowledged, timestamp_ms, snoozed_until_ms: None,
                });
            } else if let Some(until) = ping.snoozed_until_ms {
                devices::merge_peer_receipt(&mut persisted, device_sync::NotificationReceipt {
                    ref_id: ping.id, source_kind: PopupSourceKind::InstantPing, occurrence_key: None,
                    status: ReceiptStatus::Snoozed, timestamp_ms: until.saturating_sub(SNOOZE_DURATION_MS), snoozed_until_ms: Some(until),
                });
            }
        }
        let legacy_reminder_snoozes: Vec<_> = persisted.reminders.iter()
            .filter(|reminder| reminder.direction != MessageDirection::Outgoing)
            .filter_map(|reminder| {
                let until = reminder.snoozed_until_ms?;
                let occurrence = reminder.last_fired_slot.as_ref()?;
                schedule_contains_occurrence(&reminder.schedule, occurrence).then(|| device_sync::NotificationReceipt {
                    ref_id: reminder.id.clone(), source_kind: PopupSourceKind::ScheduledReminder, occurrence_key: Some(occurrence.clone()),
                    status: ReceiptStatus::Snoozed, timestamp_ms: until.saturating_sub(SNOOZE_DURATION_MS), snoozed_until_ms: Some(until),
                })
            }).collect();
        for receipt in legacy_reminder_snoozes { devices::merge_peer_receipt(&mut persisted, receipt); }
        clear_outgoing_snoozes(&mut persisted);
        device_sync::coalesce_paired_contacts(&mut persisted);
        device_sync::purge_revoked_contacts(&mut persisted);
        device_sync::capture_changes(&mut persisted);
        // Identity migration must be durable before its inbox is advertised.
        store.save(&persisted).map_err(|error| error.to_string())?;

        let (events_tx, _) = broadcast::channel(64);
        let service = Self {
            store,
            transport,
            inner: Mutex::new(InnerState {
                persisted,
                sync_status: SyncStatusInfo::default(),
                update_status: UpdateStatusInfo::idle(env!("CARGO_PKG_VERSION")),
                active_popup: None,
                latest_pending_arrival: None,
                runtime_suppressed: false,
                devices_ready: false,
                device_barrier: false,
                device_received: HashSet::new(),
                last_device_published: None,
                last_requests_published: None,
                device_membership_confirmed: false,
                device_pending_snapshots: Default::default(),
                contact_waiting: HashSet::new(),
                update_notice: None,
            }),
            events_tx,
        };
        {
            let mut inner = service.inner.lock().unwrap();
            if !inner.persisted.device_sync.pairing_code.is_empty() && !inner.persisted.device_sync.removed {
                // Unconfirmed messages remain unread across a process restart.
                let unread: Vec<_> = inner.persisted.instant_pings.iter().filter(|p| p.direction != MessageDirection::Outgoing && p.acknowledged_at_ms.is_none()).map(|p| p.id.clone()).collect();
                inner.persisted.seen_remote_ping_ids.retain(|id| !unread.contains(id));
                reconcile_receipts(&mut inner, Utc::now().timestamp_millis());
                recover_unread_pings(&mut inner);
                service.save_inner(&mut inner).map_err(|error| error.to_string())?;
            }
        }
        service.reconfigure_sync_transport();
        service.publish_all_room_states();
        service.publish_pending_contact_requests();
        service.publish_device_state(true);
        Ok(service)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ServiceEvent> {
        self.events_tx.subscribe()
    }

    pub fn generate_pairing_code(&self) -> String {
        generate_pairing_code()
    }

    pub fn get_snapshot(&self) -> AppStateSnapshot {
        let guard = self.inner.lock().unwrap();
        build_snapshot(&guard)
    }

    pub fn hide_popup_when_screen_sharing(&self) -> bool {
        self.inner.lock().unwrap().persisted.preferences.hide_popup_when_screen_sharing
    }

    pub fn get_active_popup(&self) -> Option<PopupPayload> {
        self.inner.lock().unwrap().active_popup.clone()
    }

    pub fn clear_active_popup(&self) {
        self.inner.lock().unwrap().active_popup = None;
    }

    /// Moves the currently active non-preview popup back to the front of the persistent queue
    /// when a runtime guard (e.g. screen-sharing race) suppresses display, ensuring zero loss.
    pub fn requeue_active_popup(&self) {
        let maybe_snap = {
            let mut guard = self.inner.lock().unwrap();
            if let Some(mut active) = guard.active_popup.take() {
                if active.source_kind.is_update_notice() {
                    updates::hold_update_notice(&mut guard, active);
                } else if !active.is_preview {
                    active.queued_remaining = 0;
                    let dup = guard.persisted.pending_popups.iter().any(|p| {
                        device_sync::popup_key(p) == device_sync::popup_key(&active)
                    });
                    if !dup {
                        guard.persisted.pending_popups.insert(0, active);
                        limit_pending_popups(&mut guard.persisted, true);
                    }
                    // Keep the unread notice hidden even if the disk is full.
                    // Its last committed open_notification is recovered on
                    // restart, and a successful resume persists the queue.
                    if let Err(error) = self.save_inner(&mut guard) {
                        tracing::warn!(%error, "Failed to persist the deferred notification");
                    }
                }
                Some(build_snapshot(&guard))
            } else {
                None
            }
        };
        if let Some(snap) = maybe_snap {
            // Presentation and its queue are local to this computer.
            let _ = self.events_tx.send(ServiceEvent::StateChanged(snap));
        }
    }

    /// Resume queued notifications when display privacy and all other guards allow it.
    pub fn set_runtime_suppressed(&self, suppressed: bool) {
        let now_ms = Utc::now().timestamp_millis();
        let (flushed_popup, maybe_snap) = {
            let mut guard = self.inner.lock().unwrap();
            let was = guard.runtime_suppressed;
            guard.runtime_suppressed = suppressed;
            if was && !suppressed {
                let mut checkpoint = guard.clone();
                // A failed flush must leave the transition retryable on the
                // next privacy poll, before emitting any visible notification.
                checkpoint.runtime_suppressed = was;
                let next = pop_next_pending_popup(&mut guard, now_ms);
                if next.is_some() {
                    if self.save_transaction(&mut guard, checkpoint).is_err() { return; }
                    (next, Some(build_snapshot(&guard)))
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            }
        };
        if let Some(popup) = flushed_popup {
            let _ = self.events_tx.send(ServiceEvent::PopupTriggered(popup));
        }
        if let Some(snap) = maybe_snap {
            self.emit_state_changed(snap);
        }
    }

    pub fn get_update_status(&self) -> UpdateStatusInfo {
        self.inner.lock().unwrap().update_status.clone()
    }

    /// Opt-in presentation change only: put the current unread notice behind the
    /// queue and present the newest fresh arrival. No acknowledgement or snooze.
    /// A no-op emits nothing, so StateChanged listeners cannot rotate old items.
    pub fn present_next_pending_popup(&self, expected: crate::domain::NotificationRef) -> Result<bool, String> {
        let now_ms = Utc::now().timestamp_millis();
        let (popup, snapshot) = {
            let mut inner = self.inner.lock().unwrap();
            let Some(active) = inner.active_popup.as_ref() else { return Ok(false); };
            if active.is_preview || active.id != expected.id || active.occurrence_key != expected.occurrence_key {
                return Ok(false);
            }
            let active_key = device_sync::popup_key(active);
            let Some(key) = inner.latest_pending_arrival.clone() else { return Ok(false); };
            let candidate = inner.persisted.pending_popups.iter().position(|p| device_sync::popup_key(p) == key);
            let Some(index) = candidate else { inner.latest_pending_arrival = None; return Ok(false); };
            let pending = &inner.persisted.pending_popups[index];
            if !can_present_popup(&inner, pending) { return Ok(false); }
            if key == active_key || pending.is_preview || receipt_blocks(&inner.persisted, pending, now_ms) ||
                (pending.is_daily_reminder && now_ms.saturating_sub(pending.created_at_ms) > DAILY_REMINDER_BACKLOG_MAX_AGE_MS) {
                inner.latest_pending_arrival = None;
                return Ok(false);
            }
            let checkpoint = inner.clone();
            let mut next = inner.persisted.pending_popups.remove(index);
            let mut previous = inner.active_popup.take().unwrap();
            previous.queued_remaining = 0;
            if previous.source_kind.is_update_notice() {
                updates::hold_update_notice(&mut inner, previous);
            } else if !inner.persisted.pending_popups.iter().any(|p| device_sync::popup_key(p) == active_key) {
                inner.persisted.pending_popups.push(previous);
            }
            next.auto_expand = inner.persisted.preferences.auto_expand_popup;
            next.queued_remaining = pending_popup_count(&inner.persisted);
            apply_snooze_on_delivery(&mut inner.persisted, &mut next, now_ms);
            inner.active_popup = Some(next.clone());
            inner.latest_pending_arrival = None;
            self.save_transaction(&mut inner, checkpoint)?;
            (next, build_snapshot(&inner))
        };
        let _ = self.events_tx.send(ServiceEvent::PopupTriggered(popup));
        self.emit_state_changed(snapshot);
        Ok(true)
    }

    pub fn set_update_status(&self, status: UpdateStatusInfo) -> AppStateSnapshot {
        let snap = {
            let mut guard = self.inner.lock().unwrap();
            guard.update_status = status;
            build_snapshot(&guard)
        };
        self.emit_state_changed(snap.clone());
        snap
    }

    pub fn create_reminder(&self, input: CreateReminderInput) -> Result<AppStateSnapshot, String> {
        self.create_reminder_for_recipient(input, None)
    }

    pub fn create_reminder_for_recipient(&self, input: CreateReminderInput, expected: Option<&str>) -> Result<AppStateSnapshot, String> {
        let title = input.title.trim().to_string();
        if title.is_empty() {
            return Err("请输入提醒内容".to_string());
        }
        let schedule = normalize_schedule_rule(input.schedule)?;
        validate_future_once(&schedule, Local::now().naive_local())?;
        let now_ms = Utc::now().timestamp_millis();

        let (snapshot, maybe_room_sync) = {
            let mut guard = self.inner.lock().unwrap();
            let checkpoint=guard.clone();
            let contact = guard
                .persisted
                .contacts
                .iter()
                .find(|c| c.id == input.target_contact_id)
                .cloned()
                .ok_or_else(|| "未找到对应的提醒对象".to_string())?;
            check_recipient(&contact, expected)?;

            let direction = if contact.is_self {
                MessageDirection::SelfOnly
            } else {
                MessageDirection::Outgoing
            };

            let reminder = Reminder {
                id: uuid::Uuid::new_v4().to_string(),
                title: title.clone(),
                sender_device_id: guard.persisted.profile.device_id.clone(),
                sender_name: guard.persisted.profile.display_name.clone(),
                sender_avatar_id: guard.persisted.profile.avatar_id.clone(),
                sender_custom_avatar_url: guard.persisted.profile.custom_avatar_url.clone(),
                target_contact_id: contact.id.clone(),
                target_name: contact.name.clone(),
                direction: direction.clone(),
                schedule: schedule.clone(),
                enabled: true,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                last_fired_slot: None,
                snoozed_until_ms: None,
            };

            let kind = match schedule {
                ScheduleRule::Daily { .. } => HistoryKind::Daily,
                ScheduleRule::Once { .. } => HistoryKind::Once,
            };
            let next_desc = next_trigger_local(&reminder, Local::now().naive_local())
                .map(|dt| format_trigger_label(dt, Local::now().naive_local()))
                .unwrap_or_else(|| "已设定".to_string());

            push_history(
                &mut guard.persisted.history,
                HistoryEntry {
                    id: uuid::Uuid::new_v4().to_string(),
                    ref_id: reminder.id.clone(),
                    title,
                    peer_name: contact.name.clone(),
                    direction,
                    kind,
                    status: HistoryStatus::Scheduled,
                    timestamp_ms: now_ms,
                    detail: format!("发给 {} · 下次 {}", contact.name, next_desc),
                },
            );

            guard.persisted.reminders.insert(0, reminder);
            self.save_transaction(&mut guard,checkpoint)?;

            let room_sync = build_room_state_for_contact(&guard.persisted, &contact.id);
            (build_snapshot(&guard), room_sync)
        };

        if let Some((room, wire_state)) = maybe_room_sync {
            self.transport.publish_state(room, wire_state);
        }

        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    pub fn toggle_reminder(&self, reminder_id: &str, enabled: bool) -> Result<AppStateSnapshot, String> {
        let now_ms = Utc::now().timestamp_millis();
        let (snapshot, maybe_room_sync, dismissed, next) = {
            let mut guard = self.inner.lock().unwrap();
            let checkpoint=guard.clone();
            let (target_contact_id, fired_once) = {
                let rem = guard
                    .persisted
                    .reminders
                    .iter_mut()
                    .find(|r| r.id == reminder_id)
                    .ok_or_else(|| "未找到该提醒".to_string())?;
                let fired_once = rem.last_fired_slot.as_ref().filter(|slot| {
                    matches!(rem.schedule, ScheduleRule::Once { .. }) && schedule_contains_occurrence(&rem.schedule, slot)
                }).cloned();
                if enabled {
                    if fired_once.is_some() { return Err("once_time_in_past".into()); }
                    validate_future_once(&rem.schedule, Local::now().naive_local())?;
                }
                rem.enabled = enabled;
                rem.updated_at_ms = now_ms;
                if !enabled {
                    rem.snoozed_until_ms = None;
                }
                let target = (rem.direction != MessageDirection::SelfOnly).then(|| rem.target_contact_id.clone());
                (target, fired_once)
            };
            if !enabled {
                reminder_queue::cancel_pending_occurrences(&mut guard, reminder_id, fired_once, now_ms);
            }
            let dismissed = reconcile_receipts(&mut guard, now_ms);
            let next = if dismissed { pop_next_pending_popup(&mut guard, now_ms) } else { None };
            self.save_transaction(&mut guard,checkpoint)?;
            let room_sync = target_contact_id
                .as_deref()
                .and_then(|cid| build_room_state_for_contact(&guard.persisted, cid));
            (build_snapshot(&guard), room_sync, dismissed, next)
        };

        if let Some((room, wire_state)) = maybe_room_sync {
            self.transport.publish_state(room, wire_state);
        }
        if let Some(next) = next { let _ = self.events_tx.send(ServiceEvent::PopupTriggered(next)); }
        else if dismissed { let _ = self.events_tx.send(ServiceEvent::PopupDismissed); }
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    /// 编辑自己创建的提醒（来自对方的提醒只读）。对象变更时，新旧两个配对房间都会重新发布状态。
    pub fn update_reminder(&self, input: UpdateReminderInput) -> Result<AppStateSnapshot, String> {
        self.patch_reminder(PatchReminderInput {
            id: input.id, title: Some(input.title), target_contact_id: Some(input.target_contact_id), schedule: Some(input.schedule),
            expected_target_contact_id: None,
        })
    }

    pub fn patch_reminder(&self, input: PatchReminderInput) -> Result<AppStateSnapshot, String> {
        self.patch_reminder_for_recipient(input, None)
    }

    pub fn patch_reminder_for_recipient(&self, input: PatchReminderInput, expected: Option<&str>) -> Result<AppStateSnapshot, String> {
        let title = input.title.map(|title| title.trim().to_string());
        if title.as_deref() == Some("") {
            return Err("请输入提醒内容".to_string());
        }
        let schedule = input.schedule.map(normalize_schedule_rule).transpose()?;
        let now_ms = Utc::now().timestamp_millis();

        let (snapshot, room_syncs, dismissed, next) = {
            let mut guard = self.inner.lock().unwrap();
            let index = guard.persisted.reminders.iter().position(|r| r.id == input.id).ok_or("未找到该提醒")?;
            let previous = &guard.persisted.reminders[index];
            if previous.direction == MessageDirection::Incoming {
                return Err("对方设置的提醒不能修改".to_string());
            }
            if input.expected_target_contact_id.as_ref().is_some_and(|id| *id != previous.target_contact_id) {
                return Err("reminder_recipient_changed".into());
            }
            let schedule_changed = schedule.as_ref().is_some_and(|schedule| *schedule != previous.schedule);
            if let Some(schedule) = schedule.as_ref().filter(|_| schedule_changed) {
                validate_future_once(schedule, Local::now().naive_local())?;
            }
            let target_id = input.target_contact_id.as_deref().unwrap_or(&previous.target_contact_id);
            let contact = guard
                .persisted
                .contacts
                .iter()
                .find(|c| c.id == target_id)
                .cloned()
                .ok_or_else(|| "未找到对应的提醒对象".to_string())?;
            check_recipient(&contact, expected)?;
            let target_changed = contact.id != previous.target_contact_id;
            let previous_target = (previous.direction == MessageDirection::Outgoing).then(|| previous.target_contact_id.clone());
            let checkpoint = guard.clone();
            let reminder = &mut guard.persisted.reminders[index];
            if let Some(title) = title { reminder.title = title; }
            if schedule_changed && matches!(reminder.schedule, ScheduleRule::Once { .. })
                && (reminder.last_fired_slot.is_some() || validate_future_once(&reminder.schedule, Local::now().naive_local()).is_err()) {
                reminder.enabled = true;
            }
            if let Some(schedule) = schedule { reminder.schedule = schedule; }
            if target_changed {
                reminder.target_contact_id = contact.id.clone();
                reminder.target_name = contact.name.clone();
                reminder.direction = if contact.is_self { MessageDirection::SelfOnly } else { MessageDirection::Outgoing };
            }
            reminder.updated_at_ms = now_ms;
            let (dismissed, next) = if target_changed || schedule_changed {
                reminder.last_fired_slot = None;
                reminder.snoozed_until_ms = None;
                let obsolete = |popup: &PopupPayload| !popup.is_preview && popup.source_kind == PopupSourceKind::ScheduledReminder && popup.id == input.id;
                guard.persisted.pending_popups.retain(|popup| !obsolete(popup));
                guard.persisted.deferred_once_reminders.retain(|entry| entry.reminder_id != input.id);
                let dismissed = guard.active_popup.as_ref().is_some_and(obsolete);
                if dismissed { guard.active_popup = None; }
                (dismissed, pop_next_pending_popup(&mut guard, now_ms))
            } else {
                let dismissed = reconcile_receipts(&mut guard, now_ms);
                let next = if dismissed { pop_next_pending_popup(&mut guard, now_ms) } else { None };
                (dismissed, next)
            };
            self.save_transaction(&mut guard,checkpoint)?;

            let mut rooms: Vec<String> = Vec::new();
            if let Some(prev) = previous_target {
                rooms.push(prev);
            }
            if !contact.is_self && !rooms.contains(&contact.id) {
                rooms.push(contact.id.clone());
            }
            let syncs: Vec<_> = rooms
                .iter()
                .filter_map(|cid| build_room_state_for_contact(&guard.persisted, cid))
                .collect();
            (build_snapshot(&guard), syncs, dismissed, next)
        };

        for (room, wire_state) in room_syncs {
            self.transport.publish_state(room, wire_state);
        }
        if let Some(next) = next { let _ = self.events_tx.send(ServiceEvent::PopupTriggered(next)); }
        else if dismissed { let _ = self.events_tx.send(ServiceEvent::PopupDismissed); }
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    pub fn delete_reminder(&self, reminder_id: &str) -> Result<AppStateSnapshot, String> {
        let (snapshot, maybe_room_sync, dismissed, next) = {
            let mut guard = self.inner.lock().unwrap();
            let Some(removed) = guard.persisted.reminders.iter().find(|r| r.id == reminder_id).cloned() else {
                return Ok(build_snapshot(&guard));
            };
            let checkpoint = guard.clone();
            guard.persisted.reminders.retain(|r| r.id != reminder_id);
            let dismissed = pairing::clear_orphaned_active(&mut guard);
            let next = pop_next_pending_popup(&mut guard, Utc::now().timestamp_millis());
            self.save_transaction(&mut guard, checkpoint)?;

            let room_sync = if removed.direction == MessageDirection::Outgoing {
                build_room_state_for_contact(&guard.persisted, &removed.target_contact_id)
            } else {
                None
            };
            (build_snapshot(&guard), room_sync, dismissed, next)
        };

        if let Some((room, wire_state)) = maybe_room_sync {
            self.transport.publish_state(room, wire_state);
        }
        if let Some(next) = next { let _ = self.events_tx.send(ServiceEvent::PopupTriggered(next)); }
        else if dismissed { let _ = self.events_tx.send(ServiceEvent::PopupDismissed); }
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    pub fn send_instant_ping(&self, input: SendInstantPingInput) -> Result<AppStateSnapshot, String> {
        self.send_instant_ping_for_recipient(input, None)
    }

    pub fn send_instant_ping_for_recipient(&self, input: SendInstantPingInput, expected: Option<&str>) -> Result<AppStateSnapshot, String> {
        self.send_ping(input, false, expected)
    }

    pub fn send_quick_ping(&self, input: SendInstantPingInput) -> Result<AppStateSnapshot, String> {
        self.send_quick_ping_for_recipient(input, None)
    }

    pub fn send_quick_ping_for_recipient(&self, input: SendInstantPingInput, expected: Option<&str>) -> Result<AppStateSnapshot, String> {
        self.send_ping(input, true, expected)
    }

    fn send_ping(&self, input: SendInstantPingInput, require_pairing: bool, expected: Option<&str>) -> Result<AppStateSnapshot, String> {
        let content = input.content.trim().to_string();
        if content.is_empty() {
            return Err("请输入想说的话".to_string());
        }
        let reply_to_id = sanitize_reply_id(input.reply_to_id);
        let reply_to_message = sanitize_reply_message(input.reply_to_message);
        let now_ms = Utc::now().timestamp_millis();
        let unavailable_recipient = if require_pairing { "quick_send_recipient_unavailable" } else { "未找到对应的提醒对象" };

        let (snapshot, local_popup, maybe_live, maybe_state) = {
            let mut guard = self.inner.lock().unwrap();
            let contact = guard
                .persisted
                .contacts
                .iter()
                .find(|c| c.id == input.target_contact_id)
                .cloned()
                .ok_or_else(|| unavailable_recipient.to_string())?;
            check_recipient(&contact, expected)?;
            let room = room_subscription_for_contact(&contact);
            let paired_recipient = contact.pending_request.is_none()
                && room.as_ref().is_some_and(|room| !guard.persisted.revoked_pairings.contains_key(&room.room_id));
            if require_pairing && (guard.persisted.device_sync.removed || !(contact.is_self || paired_recipient)) {
                return Err(unavailable_recipient.into());
            }
            let checkpoint=guard.clone();

            let direction = if contact.is_self {
                MessageDirection::SelfOnly
            } else {
                MessageDirection::Outgoing
            };

            let ping = InstantPing {
                id: uuid::Uuid::new_v4().to_string(),
                content: content.clone(),
                sender_device_id: guard.persisted.profile.device_id.clone(),
                sender_name: guard.persisted.profile.display_name.clone(),
                sender_avatar_id: guard.persisted.profile.avatar_id.clone(),
                sender_custom_avatar_url: guard.persisted.profile.custom_avatar_url.clone(),
                target_contact_id: contact.id.clone(),
                target_name: contact.name.clone(),
                direction: direction.clone(),
                created_at_ms: now_ms,
                acknowledged_at_ms: None,
                snoozed_until_ms: None,
                reply_to_id: reply_to_id.clone(),
                reply_to_message: reply_to_message.clone(),
            };

            push_history(
                &mut guard.persisted.history,
                HistoryEntry {
                    id: uuid::Uuid::new_v4().to_string(),
                    ref_id: ping.id.clone(),
                    title: content.clone(),
                    peer_name: contact.name.clone(),
                    direction: direction.clone(),
                    kind: HistoryKind::Instant,
                    status: if contact.is_self {
                        HistoryStatus::Delivered
                    } else {
                        HistoryStatus::Sent
                    },
                    timestamp_ms: now_ms,
                    detail: if reply_to_message.is_some() {
                        format!("回复 {}", contact.name)
                    } else {
                        format!("立即发送给 {}", contact.name)
                    },
                },
            );

            let local_payload = if contact.is_self {
                Some(PopupPayload {
                    id: ping.id.clone(),
                                occurrence_key: None,
                    source_kind: PopupSourceKind::InstantPing,
                    header_label: popup_header_for_ping(
                        &guard.persisted.profile.display_name,
                        reply_to_message.as_deref(),
                        false,
                    ),
                    message: content.clone(),
                    avatar_id: guard.persisted.profile.avatar_id.clone(),
                    custom_avatar_url: guard.persisted.profile.custom_avatar_url.clone(),
                    sender_name: guard.persisted.profile.display_name.clone(),
                    created_at_ms: now_ms,
                    is_snooze_followup: false,
                    origin_contact_id: Some(contact.id.clone()),
                    auto_expand: guard.persisted.preferences.auto_expand_popup,
                    is_preview: false,
                    is_default_preview: false,
                    queued_remaining: 0,
                    is_daily_reminder: false,
                    relation: None,
                    reply_to_message: reply_to_message.clone(),
                })
            } else {
                None
            };

            let maybe_live = room.map(|room| {
                let (sender_custom_avatar_url, sender_animated_avatar_url) =
                    crate::validation::split_animated_avatar(&guard.persisted.profile.custom_avatar_url);
                let event = WireLiveEvent::InstantPing {
                    sender_user_id: Some(guard.persisted.device_sync.user_id.clone()),
                    sender_device_id: guard.persisted.profile.device_id.clone(),
                    sender_name: guard.persisted.profile.display_name.clone(),
                    sender_avatar_id: guard.persisted.profile.avatar_id.clone(),
                    sender_custom_avatar_url,
                    sender_animated_avatar_url,
                    ping: WireInstantPing {
                        id: ping.id.clone(),
                        content: ping.content.clone(),
                        created_at_ms: ping.created_at_ms,
                        reply_to_id: ping.reply_to_id.clone(),
                        reply_to_message: ping.reply_to_message.clone(),
                    },
                };
                (room, event)
            });

            guard.persisted.instant_pings.insert(0, ping);
            let local_popup = local_payload.and_then(|payload| enqueue_popup(&mut guard, payload));

            self.save_transaction(&mut guard,checkpoint)?;

            let maybe_state = if !contact.is_self {
                build_room_state_for_contact(&guard.persisted, &contact.id)
            } else {
                None
            };

            (build_snapshot(&guard), local_popup, maybe_live, maybe_state)
        };

        if let Some((room, live_event)) = maybe_live {
            self.transport.publish_live(room, live_event);
        }
        if let Some((room, state)) = maybe_state {
            self.transport.publish_state(room, state);
        }

        if let Some(popup) = local_popup {
            let _ = self.events_tx.send(ServiceEvent::PopupTriggered(popup));
        }
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    pub fn update_profile(&self, input: UpdateProfileInput) -> Result<AppStateSnapshot, String> {
        if !crate::validation::valid_custom_avatar(&input.custom_avatar_url) { return Err("invalid_custom_avatar".into()); }
        let display_name = input.display_name.trim().to_string();
        if display_name.is_empty() {
            return Err("昵称不能为空".to_string());
        }
        let now_ms = Utc::now().timestamp_millis();

        let (snapshot, rooms_to_publish, live_broadcast) = {
            let mut guard = self.inner.lock().unwrap();
            let checkpoint=guard.clone();
            guard.persisted.profile.display_name = display_name.clone();
            guard.persisted.profile.avatar_id = input.avatar_id.clone();
            guard.persisted.profile.custom_avatar_url = input.custom_avatar_url.clone();

            if let Some(self_contact) = guard.persisted.contacts.iter_mut().find(|c| c.is_self) {
                self_contact.name = display_name;
                self_contact.avatar_id = input.avatar_id;
                self_contact.custom_avatar_url = input.custom_avatar_url;
                self_contact.avatar_synced = true;
            }
            self.save_transaction(&mut guard,checkpoint)?;

            let rooms_to_publish: Vec<_> = guard
                .persisted
                .contacts
                .iter()
                .filter(|c| !c.is_self && !c.pairing_secret.trim().is_empty())
                .filter_map(|c| build_room_state_for_contact(&guard.persisted, &c.id))
                .collect();
            let live_event = build_profile_live_event(&guard.persisted, now_ms);
            let live_rooms: Vec<_> = rooms_to_publish
                .iter()
                .map(|(room, _)| (room.clone(), live_event.clone()))
                .collect();

            (build_snapshot(&guard), rooms_to_publish, live_rooms)
        };

        for (room, state) in rooms_to_publish {
            self.transport.publish_state(room, state);
        }
        for (room, event) in live_broadcast {
            self.transport.publish_live(room, event);
        }
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    pub fn update_preferences(&self, preferences: AppPreferences) -> Result<AppStateSnapshot, String> {
        self.patch_preferences(preferences.into())
    }

    pub fn patch_preferences(&self, mut patch: PreferencesPatch) -> Result<AppStateSnapshot, String> {
        if let Some(raw_shortcut) = patch.quick_send_shortcut.take() {
            patch.quick_send_shortcut = Some(crate::shortcut::normalize_shortcut(&raw_shortcut)?);
        }
        let now_ms = Utc::now().timestamp_millis();
        let (snapshot, rooms_to_publish, live_broadcast, flushed_popup) = {
            let mut guard = self.inner.lock().unwrap();
            let checkpoint = guard.clone();
            let was_dnd = guard.persisted.preferences.dnd_enabled;
            patch.apply(&mut guard.persisted.preferences);
            let preferences = guard.persisted.preferences.clone();
            let dnd_changed = was_dnd != preferences.dnd_enabled;

            if let Some(self_contact) = guard.persisted.contacts.iter_mut().find(|c| c.is_self) {
                self_contact.remote_dnd_enabled = preferences.dnd_enabled;
            }

            let flushed_popup = if was_dnd && !preferences.dnd_enabled {
                pop_next_pending_popup(&mut guard, now_ms)
            } else {
                None
            };

            self.save_transaction(&mut guard, checkpoint)?;

            if dnd_changed {
                let rooms_to_publish: Vec<_> = guard
                    .persisted
                    .contacts
                    .iter()
                    .filter(|c| !c.is_self && !c.pairing_secret.trim().is_empty())
                    .filter_map(|c| build_room_state_for_contact(&guard.persisted, &c.id))
                    .collect();
                let live_event = build_profile_live_event(&guard.persisted, now_ms);
                let live_rooms: Vec<_> = rooms_to_publish
                    .iter()
                    .map(|(room, _)| (room.clone(), live_event.clone()))
                    .collect();
                (build_snapshot(&guard), rooms_to_publish, live_rooms, flushed_popup)
            } else {
                (build_snapshot(&guard), Vec::new(), Vec::new(), flushed_popup)
            }
        };

        for (room, state) in rooms_to_publish {
            self.transport.publish_state(room, state);
        }
        for (room, event) in live_broadcast {
            self.transport.publish_live(room, event);
        }
        if let Some(popup) = flushed_popup {
            let _ = self.events_tx.send(ServiceEvent::PopupTriggered(popup));
        }
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    pub fn upsert_contact(&self, input: UpsertContactInput) -> Result<AppStateSnapshot, String> {
        if !crate::validation::valid_custom_avatar(&input.custom_avatar_url) { return Err("invalid_custom_avatar".into()); }
        let remark = input.name.trim();
        let pairing_secret = input.pairing_secret.trim();

        let (snapshot, target_contact_id) = {
            let mut guard = self.inner.lock().unwrap();
            let checkpoint=guard.clone();
            if derive_room_keys(pairing_secret).map_or(false, |keys| guard.persisted.revoked_pairings.contains_key(&keys.room_id)) { return Err("pairing_code_revoked".into()); }
            let cid = if let Some(existing_id) = input.id.filter(|s| !s.trim().is_empty()) {
                if let Some(existing) = guard
                    .persisted
                    .contacts
                    .iter_mut()
                    .find(|c| c.id == existing_id)
                {
                    if !existing.is_self {
                        if !existing.pairing_secret.trim().is_empty() && existing.pairing_secret != pairing_secret { return Err("pairing_change_requires_unpair".into()); }
                        if remark.is_empty() && pairing_secret.is_empty() && existing.pending_request.is_none() {
                            return Err("提醒对象名称不能为空".into());
                        }
                        let secret_changed = existing.pairing_secret != pairing_secret;
                        existing.relation = input.relation.clone();
                        existing.pairing_secret = pairing_secret.to_string();
                        if secret_changed {
                            // Pairing changed or cleared: wait for the new peer to sync avatar & DND state.
                            existing.avatar_synced = false;
                            existing.remote_dnd_enabled = false;
                            existing.peer_nickname = None;
                        }
                        existing.set_remark(remark);
                        // Preserve peer-controlled avatar once synced; only update unsynced placeholder if explicitly set.
                        if !existing.avatar_synced && !input.avatar_id.trim().is_empty() {
                            existing.avatar_id = input.avatar_id.clone();
                        }
                    } else {
                        if remark.is_empty() { return Err("提醒对象名称不能为空".into()); }
                        existing.name = remark.to_string();
                        if !input.avatar_id.trim().is_empty() {
                            existing.avatar_id = input.avatar_id.clone();
                        }
                        existing.custom_avatar_url = input.custom_avatar_url.clone();
                        let next_avatar_id = existing.avatar_id.clone();
                        guard.persisted.profile.display_name = remark.to_string();
                        guard.persisted.profile.avatar_id = next_avatar_id;
                        guard.persisted.profile.custom_avatar_url = input.custom_avatar_url;
                    }
                } else { return Err("未找到对应的提醒对象".into()); }
                existing_id
            } else {
                if remark.is_empty() && pairing_secret.is_empty() {
                    return Err("提醒对象名称不能为空".into());
                }
                let new_id = uuid::Uuid::new_v4().to_string();
                let default_avatar = if input.avatar_id.trim().is_empty() {
                    default_avatar_for_relation(&input.relation).to_string()
                } else {
                    input.avatar_id
                };
                guard.persisted.contacts.push(Contact {
                    id: new_id.clone(),
                    name: if remark.is_empty() { UNKNOWN_PEER_NAME } else { remark }.to_string(),
                    name_is_remark: !remark.is_empty(),
                    peer_nickname: None,
                    relation: input.relation,
                    avatar_id: default_avatar,
                    custom_avatar_url: None,
                    pairing_secret: pairing_secret.to_string(),
                    is_self: false,
                    remote_dnd_enabled: false,
                    avatar_synced: false,
                    pending_request: None,
                    request_approval: None,
                });
                new_id
            };
            let name = guard.persisted.contacts.iter().find(|c| c.id == cid && !c.is_self).map(|c| c.name.clone());
            if let Some(name) = name { relabel_incoming(&mut guard.persisted, &cid, &name); }

            self.save_transaction(&mut guard,checkpoint)?;
            (build_snapshot(&guard), cid)
        };

        self.reconfigure_sync_transport();
        self.publish_room_state_by_id(&target_contact_id);
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    pub fn patch_contact(&self, input: PatchContactInput) -> Result<AppStateSnapshot, String> {
        let snapshot = {
            let mut guard = self.inner.lock().unwrap();
            let checkpoint = guard.clone();
            let contact = guard.persisted.contacts.iter_mut().find(|c| c.id == input.id && !c.is_self)
                .ok_or("未找到对应的提醒对象")?;
            if let Some(name) = input.name {
                let name = name.trim();
                if name.is_empty() && contact.pairing_secret.is_empty() && contact.pending_request.is_none() {
                    return Err("提醒对象名称不能为空".into());
                }
                contact.set_remark(name);
            }
            if let Some(relation) = input.relation { contact.relation = relation; }
            let name = contact.name.clone();
            relabel_incoming(&mut guard.persisted, &input.id, &name);
            self.save_transaction(&mut guard, checkpoint)?;
            build_snapshot(&guard)
        };
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    pub fn delete_contact(&self, contact_id: &str) -> Result<AppStateSnapshot, String> {
        let (snapshot,dismissed,removed) = {
            let mut guard = self.inner.lock().unwrap();
            let checkpoint = (guard.persisted.clone(), guard.active_popup.clone());
            if guard
                .persisted
                .contacts
                .iter()
                .any(|c| c.id == contact_id && c.is_self)
            {
                return Err("不能删除「自己」".to_string());
            }
            let removed = guard.persisted.contacts.iter().find(|c|c.id==contact_id).cloned();
            if let Some(contact) = removed.clone() {
                contact_requests::remember_withdrawal(&mut guard.persisted, &contact);
                if let Ok(keys) = derive_room_keys(&contact.pairing_secret) { guard.persisted.revoked_pairings.insert(keys.room_id, contact.pairing_secret); }
            }
            guard.persisted.contacts.retain(|c| c.id != contact_id);
            guard.persisted.reminders.retain(|r|r.target_contact_id!=contact_id);
            guard.persisted.pending_popups.retain(|p|p.origin_contact_id.as_deref()!=Some(contact_id));
            device_sync::purge_revoked_contacts(&mut guard.persisted);
            let dismissed=pairing::clear_orphaned_active(&mut guard);
            if let Err(error) = self.save_inner(&mut guard) { guard.persisted=checkpoint.0;guard.active_popup=checkpoint.1;return Err(error.to_string()); }
            (build_snapshot(&guard),dismissed,removed)
        };
        if let Some(contact) = &removed { self.withdraw_contact_request(contact); }
        self.reconfigure_sync_transport();
        if dismissed { let _ = self.events_tx.send(ServiceEvent::PopupDismissed); }
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    /// Deletes this user's history row, keeping the underlying message and receipt.
    pub fn delete_history(&self, entry_id: String) -> Result<AppStateSnapshot, String> {
        let snapshot={
            let mut inner=self.inner.lock().unwrap();
            if !inner.persisted.history.iter().any(|h|h.id==entry_id) { return Ok(build_snapshot(&inner)); }
            let checkpoint=inner.persisted.clone();
            inner.persisted.history.retain(|h|h.id!=entry_id);
            if let Err(error)=self.save_inner(&mut inner) { inner.persisted=checkpoint;return Err(error.to_string()); }
            build_snapshot(&inner)
        };
        self.emit_state_changed(snapshot.clone());Ok(snapshot)
    }

    pub fn update_sync_settings(&self, settings: SyncSettings) -> Result<AppStateSnapshot, String> {
        if settings.enabled && settings.broker_host.trim().is_empty() {
            return Err("公共同步通道地址不能为空".to_string());
        }
        let snapshot = {
            let mut guard = self.inner.lock().unwrap();
            let checkpoint=guard.clone();
            guard.persisted.sync_settings = settings;
            self.save_transaction(&mut guard,checkpoint)?;
            build_snapshot(&guard)
        };
        self.reconfigure_sync_transport();
        self.publish_all_room_states();
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    pub fn set_autostart_flag(&self, enabled: bool) -> Result<AppStateSnapshot, String> {
        let snapshot = {
            let mut guard = self.inner.lock().unwrap();
            let checkpoint=guard.clone();
            guard.persisted.autostart_enabled = enabled;
            self.save_transaction(&mut guard,checkpoint)?;
            build_snapshot(&guard)
        };
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    /// Triggers a preview popup immediately so the user can test the top Dynamic Island card anytime.
    pub fn trigger_preview_popup(&self, reminder_id: Option<String>) -> PopupPayload {
        let now_ms = Utc::now().timestamp_millis();
        let (popup, snapshot) = {
            let mut guard = self.inner.lock().unwrap();
            let auto_expand = guard.persisted.preferences.auto_expand_popup;
            let payload = if let Some(rid) = reminder_id {
                if let Some(rem) = guard.persisted.reminders.iter().find(|r| r.id == rid) {
                    PopupPayload {
                        // Preview actions may arrive after the real reminder has
                        // resumed. Preview IDs must never name durable work.
                        id: format!("preview-{}", uuid::Uuid::new_v4()),
                        occurrence_key: None,
                        source_kind: PopupSourceKind::ScheduledReminder,
                        header_label: "定时提醒".to_string(),
                        message: rem.title.clone(),
                        avatar_id: rem.sender_avatar_id.clone(),
                        custom_avatar_url: rem.sender_custom_avatar_url.clone(),
                        sender_name: rem.sender_name.clone(),
                        created_at_ms: now_ms,
                        is_snooze_followup: false,
                        origin_contact_id: Some(rem.target_contact_id.clone()),
                        auto_expand,
                        is_preview: true,
                        is_default_preview: false,
                        queued_remaining: 0,
                        is_daily_reminder: false,
                        relation: None,
                        reply_to_message: None,
                    }
                } else {
                    default_preview_popup(&guard.persisted, now_ms)
                }
            } else {
                default_preview_popup(&guard.persisted, now_ms)
            };

            // Preview temporarily owns the surface; it must not replace an
            // actual unread delivery. Existing preview actions then resume it.
            devices::defer_active_popup(&mut guard);
            guard.active_popup = Some(payload.clone());
            (payload, build_snapshot(&guard))
        };

        let _ = self.events_tx.send(ServiceEvent::PopupTriggered(popup.clone()));
        self.emit_state_changed(snapshot);
        popup
    }

    /// Handles clicking "✓ 知道啦" on the active top popup.
    pub fn acknowledge_popup(&self) -> Result<AppStateSnapshot, String> { self.acknowledge_popup_for(None) }

    pub fn acknowledge_popup_for(&self, expected: Option<crate::domain::NotificationRef>) -> Result<AppStateSnapshot, String> {
        let now_ms = Utc::now().timestamp_millis();
        let (snapshot, maybe_ack, next_popup, preview) = {
            let mut guard = self.inner.lock().unwrap();
            if expected.as_ref().map_or(false, |e| !guard.active_popup.as_ref().map_or(false, |p| p.id == e.id && p.occurrence_key == e.occurrence_key)) {
                return Ok(build_snapshot(&guard));
            }
            // The updater owns this action. A generic acknowledgement cannot
            // dismiss the only UI for an outstanding native update callback.
            if guard.active_popup.as_ref().is_some_and(|p| p.source_kind.is_update_notice()) {
                return Ok(build_snapshot(&guard));
            }
            let checkpoint = guard.clone();
            let active = guard.active_popup.take();
            let preview = active.as_ref().is_some_and(|popup| popup.is_preview);
            let mut ack_event = None;

            // Friend-request notices just close: no receipt, history row or peer acknowledgement.
            if let Some(popup) = active.filter(|p| !p.is_preview && !p.source_kind.is_local_notice()) {
                put_receipt(&mut guard.persisted, &popup, ReceiptStatus::Acknowledged, None);
                match popup.source_kind {
                    PopupSourceKind::ScheduledReminder => {
                        if let Some(rem) = guard
                            .persisted
                            .reminders
                            .iter_mut()
                            .find(|r| r.id == popup.id)
                        {
                            rem.snoozed_until_ms = None;
                        }
                    }
                    PopupSourceKind::InstantPing => {
                        if let Some(ping) = guard
                            .persisted
                            .instant_pings
                            .iter_mut()
                            .find(|p| p.id == popup.id)
                        {
                            ping.acknowledged_at_ms = Some(now_ms);
                            ping.snoozed_until_ms = None;
                        }
                    }
                    PopupSourceKind::ContactRequest | PopupSourceKind::ContactAccepted
                    | PopupSourceKind::UpdateAvailable | PopupSourceKind::UpdateReady => {}
                }

                push_history(
                    &mut guard.persisted.history,
                    HistoryEntry {
                        id: uuid::Uuid::new_v4().to_string(),
                        ref_id: popup.id.clone(),
                        title: popup.message.clone(),
                        peer_name: popup.sender_name.clone(),
                        direction: MessageDirection::Incoming,
                        kind: popup_history_kind(&popup),
                        status: HistoryStatus::Acknowledged,
                        timestamp_ms: now_ms,
                        detail: "已点击「知道啦」".to_string(),
                    },
                );

                if let Some(cid) = notification_target_contact_id(&guard.persisted, &popup) {
                    if let Some(contact) = guard
                        .persisted
                        .contacts
                        .iter()
                        .find(|c| c.id == cid && !c.is_self)
                    {
                        if let Some(room) = room_subscription_for_contact(contact) {
                            ack_event = Some((
                                room,
                                WireLiveEvent::Ack {
                                    sender_user_id: Some(guard.persisted.device_sync.user_id.clone()),
                                    ref_id: popup.id,
                                    source_kind: Some(popup.source_kind.clone()),
                                    occurrence_key: popup.occurrence_key.clone(),
                                    responder_name: guard.persisted.profile.display_name.clone(),
                                    timestamp_ms: now_ms,
                                },
                            ));
                        }
                    }
                }
            }

            let next_popup = pop_next_pending_popup(&mut guard, now_ms);
            if !preview || next_popup.is_some() {
                self.save_transaction(&mut guard, checkpoint)?;
            }
            (build_snapshot(&guard), ack_event, next_popup, preview)
        };

        // Queue the committed receipt for linked devices before notifying the contact.
        if !preview { self.publish_device_state(false); }
        if let Some((room, evt)) = maybe_ack {
            self.transport.publish_live(room, evt);
        }
        if !preview { self.publish_all_room_states(); }
        if let Some(next) = next_popup {
            let _ = self.events_tx.send(ServiceEvent::PopupTriggered(next));
        } else {
            let _ = self.events_tx.send(ServiceEvent::PopupDismissed);
        }
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    /// Atomically acknowledges the active notification and sends an instant reply back to its sender.
    pub fn reply_popup(&self, content: String) -> Result<AppStateSnapshot, String> {
        self.reply_popup_for(content, None)
    }

    pub fn reply_popup_for(
        &self,
        content: String,
        expected: Option<crate::domain::NotificationRef>,
    ) -> Result<AppStateSnapshot, String> {
        let content = content.trim().to_string();
        if content.is_empty() {
            return Err("请输入想说的话".to_string());
        }
        let now_ms = Utc::now().timestamp_millis();

        let (snapshot, maybe_ack, maybe_live, next_popup, should_publish_rooms) = {
            let mut guard = self.inner.lock().unwrap();
            let Some(active_ref) = guard.active_popup.as_ref() else {
                return Err("当前没有可回复的提醒".to_string());
            };
            if expected.as_ref().map_or(false, |e| {
                active_ref.id != e.id || active_ref.occurrence_key != e.occurrence_key
            }) {
                return Err("该提醒已关闭或已切换".to_string());
            }
            if active_ref.source_kind.is_local_notice() {
                return Err("好友请求无法直接回复".to_string());
            }

            // Preview popups reply ephemerally into a preview reply card without
            // mutating durable history or receipts or losing deferred real popups.
            if active_ref.is_preview {
                let reply_to_message = sanitize_reply_message(Some(active_ref.message.clone()));
                let preview_reply = PopupPayload {
                    id: format!("preview-reply-{}", uuid::Uuid::new_v4()),
                    occurrence_key: None,
                    source_kind: PopupSourceKind::InstantPing,
                    header_label: popup_header_for_ping(
                        &guard.persisted.profile.display_name,
                        reply_to_message.as_deref(),
                        false,
                    ),
                    message: content,
                    avatar_id: guard.persisted.profile.avatar_id.clone(),
                    custom_avatar_url: guard.persisted.profile.custom_avatar_url.clone(),
                    sender_name: guard.persisted.profile.display_name.clone(),
                    created_at_ms: now_ms,
                    is_snooze_followup: false,
                    origin_contact_id: Some("self".to_string()),
                    auto_expand: guard.persisted.preferences.auto_expand_popup,
                    is_preview: true,
                    is_default_preview: false,
                    queued_remaining: 0,
                    is_daily_reminder: false,
                    relation: None,
                    reply_to_message,
                };
                guard.active_popup = Some(preview_reply.clone());
                (build_snapshot(&guard), None, None, Some(preview_reply), false)
            } else {
                let target_id = notification_target_contact_id(&guard.persisted, active_ref)
                    .ok_or_else(|| "未找到对应的提醒对象".to_string())?
                    .to_string();
                let contact = guard
                    .persisted
                    .contacts
                    .iter()
                    .find(|c| c.id == target_id)
                    .cloned()
                    .ok_or_else(|| "未找到对应的提醒对象".to_string())?;
                if !contact.is_self
                    && (contact.pending_request.is_some() || contact.pairing_secret.trim().is_empty())
                {
                    return Err("该对象当前无法回复".to_string());
                }

                let checkpoint = guard.clone();
                let popup = guard.active_popup.take().unwrap();
                let reply_to_id = Some(popup.id.clone());
                let reply_to_message = sanitize_reply_message(Some(popup.message.clone()));

                // 1. Acknowledge the original notification.
                put_receipt(&mut guard.persisted, &popup, ReceiptStatus::Acknowledged, None);
                match popup.source_kind {
                    PopupSourceKind::ScheduledReminder => {
                        if let Some(rem) = guard
                            .persisted
                            .reminders
                            .iter_mut()
                            .find(|r| r.id == popup.id)
                        {
                            rem.snoozed_until_ms = None;
                        }
                    }
                    PopupSourceKind::InstantPing => {
                        if let Some(ping) = guard
                            .persisted
                            .instant_pings
                            .iter_mut()
                            .find(|p| p.id == popup.id)
                        {
                            ping.acknowledged_at_ms = Some(now_ms);
                            ping.snoozed_until_ms = None;
                        }
                    }
                    PopupSourceKind::ContactRequest | PopupSourceKind::ContactAccepted
                    | PopupSourceKind::UpdateAvailable | PopupSourceKind::UpdateReady => {}
                }

                push_history(
                    &mut guard.persisted.history,
                    HistoryEntry {
                        id: uuid::Uuid::new_v4().to_string(),
                        ref_id: popup.id.clone(),
                        title: popup.message.clone(),
                        peer_name: popup.sender_name.clone(),
                        direction: MessageDirection::Incoming,
                        kind: popup_history_kind(&popup),
                        status: HistoryStatus::Acknowledged,
                        timestamp_ms: now_ms,
                        detail: "已回复".to_string(),
                    },
                );

                let ack_event = if !contact.is_self {
                    room_subscription_for_contact(&contact).map(|room| {
                        (
                            room,
                            WireLiveEvent::Ack {
                                sender_user_id: Some(guard.persisted.device_sync.user_id.clone()),
                                ref_id: popup.id.clone(),
                                source_kind: Some(popup.source_kind.clone()),
                                occurrence_key: popup.occurrence_key.clone(),
                                responder_name: guard.persisted.profile.display_name.clone(),
                                timestamp_ms: now_ms,
                            },
                        )
                    })
                } else {
                    None
                };

                // 2. Create and send the reply instant ping.
                let direction = if contact.is_self {
                    MessageDirection::SelfOnly
                } else {
                    MessageDirection::Outgoing
                };
                let reply_ping = InstantPing {
                    id: uuid::Uuid::new_v4().to_string(),
                    content: content.clone(),
                    sender_device_id: guard.persisted.profile.device_id.clone(),
                    sender_name: guard.persisted.profile.display_name.clone(),
                    sender_avatar_id: guard.persisted.profile.avatar_id.clone(),
                    sender_custom_avatar_url: guard.persisted.profile.custom_avatar_url.clone(),
                    target_contact_id: contact.id.clone(),
                    target_name: contact.name.clone(),
                    direction: direction.clone(),
                    created_at_ms: now_ms,
                    acknowledged_at_ms: None,
                    snoozed_until_ms: None,
                    reply_to_id: reply_to_id.clone(),
                    reply_to_message: reply_to_message.clone(),
                };

                push_history(
                    &mut guard.persisted.history,
                    HistoryEntry {
                        id: uuid::Uuid::new_v4().to_string(),
                        ref_id: reply_ping.id.clone(),
                        title: content.clone(),
                        peer_name: contact.name.clone(),
                        direction,
                        kind: HistoryKind::Instant,
                        status: if contact.is_self {
                            HistoryStatus::Delivered
                        } else {
                            HistoryStatus::Sent
                        },
                        timestamp_ms: now_ms,
                        detail: format!("回复 {}", contact.name),
                    },
                );

                let live_event = if !contact.is_self {
                    room_subscription_for_contact(&contact).map(|room| {
                        let (sender_custom_avatar_url, sender_animated_avatar_url) =
                            crate::validation::split_animated_avatar(&guard.persisted.profile.custom_avatar_url);
                        let event = WireLiveEvent::InstantPing {
                            sender_user_id: Some(guard.persisted.device_sync.user_id.clone()),
                            sender_device_id: guard.persisted.profile.device_id.clone(),
                            sender_name: guard.persisted.profile.display_name.clone(),
                            sender_avatar_id: guard.persisted.profile.avatar_id.clone(),
                            sender_custom_avatar_url,
                            sender_animated_avatar_url,
                            ping: WireInstantPing {
                                id: reply_ping.id.clone(),
                                content: reply_ping.content.clone(),
                                created_at_ms: reply_ping.created_at_ms,
                                reply_to_id: reply_ping.reply_to_id.clone(),
                                reply_to_message: reply_ping.reply_to_message.clone(),
                            },
                        };
                        (room, event)
                    })
                } else {
                    None
                };

                let self_reply_payload = if contact.is_self {
                    Some(PopupPayload {
                        id: reply_ping.id.clone(),
                        occurrence_key: None,
                        source_kind: PopupSourceKind::InstantPing,
                        header_label: popup_header_for_ping(
                            &guard.persisted.profile.display_name,
                            reply_to_message.as_deref(),
                            false,
                        ),
                        message: content,
                        avatar_id: guard.persisted.profile.avatar_id.clone(),
                        custom_avatar_url: guard.persisted.profile.custom_avatar_url.clone(),
                        sender_name: guard.persisted.profile.display_name.clone(),
                        created_at_ms: now_ms,
                        is_snooze_followup: false,
                        origin_contact_id: Some(contact.id.clone()),
                        auto_expand: guard.persisted.preferences.auto_expand_popup,
                        is_preview: false,
                        is_default_preview: false,
                        queued_remaining: 0,
                        is_daily_reminder: false,
                        relation: None,
                        reply_to_message,
                    })
                } else {
                    None
                };

                guard.persisted.instant_pings.insert(0, reply_ping);

                let next_popup = if let Some(payload) = self_reply_payload {
                    enqueue_popup(&mut guard, payload)
                        .or_else(|| pop_next_pending_popup(&mut guard, now_ms))
                } else {
                    pop_next_pending_popup(&mut guard, now_ms)
                };

                self.save_transaction(&mut guard, checkpoint)?;
                (build_snapshot(&guard), ack_event, live_event, next_popup, true)
            }
        };

        if should_publish_rooms {
            self.publish_device_state(false);
        }
        if let Some((room, evt)) = maybe_ack {
            self.transport.publish_live(room, evt);
        }
        if let Some((room, evt)) = maybe_live {
            self.transport.publish_live(room, evt);
        }
        if should_publish_rooms {
            self.publish_all_room_states();
        }
        if let Some(next) = next_popup {
            let _ = self.events_tx.send(ServiceEvent::PopupTriggered(next));
        } else {
            let _ = self.events_tx.send(ServiceEvent::PopupDismissed);
        }
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    /// Handles clicking "稍后 10 分钟" on the active top popup.
    pub fn snooze_popup(&self, minutes: Option<i64>) -> Result<AppStateSnapshot, String> { self.snooze_popup_for(minutes, None) }

    pub fn snooze_popup_for(&self, minutes: Option<i64>, expected: Option<crate::domain::NotificationRef>) -> Result<AppStateSnapshot, String> {
        let now_ms = Utc::now().timestamp_millis();
        let delay_ms = minutes
            .map(|m| m.clamp(1, 120) * 60 * 1000)
            .unwrap_or(SNOOZE_DURATION_MS);
        let snoozed_until_ms = now_ms + delay_ms;

        let (snapshot, maybe_snooze_evt, next_popup, preview) = {
            let mut guard = self.inner.lock().unwrap();
            if expected.as_ref().map_or(false, |e| !guard.active_popup.as_ref().map_or(false, |p| p.id == e.id && p.occurrence_key == e.occurrence_key)) {
                return Ok(build_snapshot(&guard));
            }
            if guard.active_popup.as_ref().is_some_and(|p| p.source_kind.is_update_notice()) {
                return Ok(build_snapshot(&guard));
            }
            let checkpoint = guard.clone();
            let active = guard.active_popup.take();
            let preview = active.as_ref().is_some_and(|popup| popup.is_preview);
            let mut snooze_evt = None;

            // A friend-request notice is not snoozed: it closes and the request stays in the list.
            if let Some(popup) = active.filter(|p| !p.is_preview && !p.source_kind.is_local_notice()) {
                put_receipt(&mut guard.persisted, &popup, ReceiptStatus::Snoozed, Some(snoozed_until_ms));
                match popup.source_kind {
                    PopupSourceKind::ScheduledReminder => {
                        if let Some(rem) = guard
                            .persisted
                            .reminders
                            .iter_mut()
                            .find(|r| r.id == popup.id)
                        {
                            rem.snoozed_until_ms = Some(snoozed_until_ms);
                        }
                    }
                    PopupSourceKind::InstantPing => {
                        if let Some(ping) = guard
                            .persisted
                            .instant_pings
                            .iter_mut()
                            .find(|p| p.id == popup.id)
                        {
                            ping.snoozed_until_ms = Some(snoozed_until_ms);
                        }
                    }
                    PopupSourceKind::ContactRequest | PopupSourceKind::ContactAccepted
                    | PopupSourceKind::UpdateAvailable | PopupSourceKind::UpdateReady => {}
                }

                push_history(
                    &mut guard.persisted.history,
                    HistoryEntry {
                        id: uuid::Uuid::new_v4().to_string(),
                        ref_id: popup.id.clone(),
                        title: popup.message.clone(),
                        peer_name: popup.sender_name.clone(),
                        direction: MessageDirection::Incoming,
                        kind: popup_history_kind(&popup),
                        status: HistoryStatus::Snoozed,
                        timestamp_ms: now_ms,
                        detail: format!("稍后 {} 分钟再提醒", delay_ms / 60_000),
                    },
                );

                if let Some(cid) = notification_target_contact_id(&guard.persisted, &popup) {
                    if let Some(contact) = guard
                        .persisted
                        .contacts
                        .iter()
                        .find(|c| c.id == cid && !c.is_self)
                    {
                        if let Some(room) = room_subscription_for_contact(contact) {
                            snooze_evt = Some((
                                room,
                                WireLiveEvent::Snooze {
                                    sender_user_id: Some(guard.persisted.device_sync.user_id.clone()),
                                    ref_id: popup.id,
                                    source_kind: Some(popup.source_kind.clone()),
                                    occurrence_key: popup.occurrence_key.clone(),
                                    responder_name: guard.persisted.profile.display_name.clone(),
                                    snoozed_until_ms,
                                    snooze_minutes: Some(delay_ms / 60_000),
                                },
                            ));
                        }
                    }
                }
            }

            let next_popup = pop_next_pending_popup(&mut guard, now_ms);
            if !preview || next_popup.is_some() {
                self.save_transaction(&mut guard, checkpoint)?;
            }
            (build_snapshot(&guard), snooze_evt, next_popup, preview)
        };

        if !preview { self.publish_device_state(false); }
        if let Some((room, evt)) = maybe_snooze_evt {
            self.transport.publish_live(room, evt);
        }
        if !preview { self.publish_all_room_states(); }
        if let Some(next) = next_popup {
            let _ = self.events_tx.send(ServiceEvent::PopupTriggered(next));
        } else {
            let _ = self.events_tx.send(ServiceEvent::PopupDismissed);
        }
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    /// Periodic scheduler tick (called every ~2 seconds by runtime).
    pub fn tick_scheduler(&self) {
        self.tick_scheduler_at(Local::now());
    }

    fn tick_scheduler_at(&self, now: chrono::DateTime<Local>) {
        let now_local = now.naive_local();
        let now_ms = now.timestamp_millis();

        let (triggered_popup, maybe_snapshot) = {
            let mut guard = self.inner.lock().unwrap();
            if guard.persisted.device_sync.removed { return; }
            let auto_expand = guard.persisted.preferences.auto_expand_popup;
            let mut fired_list = devices::due_reminder_snoozes(&guard, now_ms);
            let schedule_due = guard.persisted.reminders.iter().any(|reminder| check_reminder_slot_due(reminder, now_local, now_ms).is_some());
            let ping_due = guard.persisted.instant_pings.iter().any(|ping| ping.direction != MessageDirection::Outgoing
                && ping.snoozed_until_ms.is_some_and(|until| until <= now_ms));
            let pending_ready = guard.active_popup.is_none() && (guard.persisted.pending_popups.iter().any(|popup| can_present_popup(&guard, popup))
                || next_deferred_once(&guard, now_ms).is_some()
                || devices::next_overflow_ping(&guard, now_ms).is_some()
                || guard.update_notice.as_ref().is_some_and(|notice| can_present_popup(&guard, notice)));
            if fired_list.is_empty() && !schedule_due && !ping_due && !pending_ready { return; }
            let checkpoint = guard.clone();
            let mut dirty = !fired_list.is_empty();

            reconcile_receipts(&mut guard, now_ms);
            // 1. Check all due reminders (including any missed Once reminders after shutdown)
            for rem in &mut guard.persisted.reminders {
                if let Some(DueTrigger::ScheduledSlot { slot_key, scheduled_at_ms, .. }) = check_reminder_slot_due(rem, now_local, now_ms) {
                    rem.last_fired_slot = Some(slot_key.clone());
                    if matches!(rem.schedule, ScheduleRule::Once { .. }) { rem.enabled = false; }
                    fired_list.push(scheduled_popup(rem, slot_key, scheduled_at_ms, false, auto_expand));
                    dirty = true;
                }
            }

            // 2. Check snoozed instant pings
            for ping in guard.persisted.instant_pings.iter_mut().filter(|ping| ping.direction != MessageDirection::Outgoing) {
                if let Some(snooze_ms) = ping.snoozed_until_ms {
                    if now_ms >= snooze_ms {
                        ping.snoozed_until_ms = None;
                        fired_list.push(PopupPayload {
                            id: ping.id.clone(),
                                occurrence_key: None,
                            source_kind: PopupSourceKind::InstantPing,
                            header_label: popup_header_for_ping(
                                &ping.sender_name,
                                ping.reply_to_message.as_deref(),
                                true,
                            ),
                            message: ping.content.clone(),
                            avatar_id: ping.sender_avatar_id.clone(),
                            custom_avatar_url: ping.sender_custom_avatar_url.clone(),
                            sender_name: ping.sender_name.clone(),
                            created_at_ms: ping.created_at_ms,
                            is_snooze_followup: true,
                            origin_contact_id: Some(ping.target_contact_id.clone()),
                            auto_expand,
                            is_preview: false,
                            is_default_preview: false,
                            queued_remaining: 0,
                            is_daily_reminder: false,
                            relation: None,
                            reply_to_message: ping.reply_to_message.clone(),
                        });
                        dirty = true;
                    }
                }
            }

            // Sort newly triggered items chronologically so oldest missed Once reminder shows first
            fired_list.sort_by_key(|p| p.created_at_ms);

            let mut emitted_popup: Option<PopupPayload> = None;
            for popup in fired_list {
                if receipt_blocks(&guard.persisted, &popup, now_ms) { continue; }
                let key = device_sync::popup_key(&popup);
                if guard.active_popup.iter().chain(guard.persisted.pending_popups.iter())
                    .any(|queued| !queued.is_preview && device_sync::popup_key(queued) == key) { continue; }
                let suppressed = !can_present_popup(&guard, &popup);
                push_history(
                    &mut guard.persisted.history,
                    HistoryEntry {
                        id: uuid::Uuid::new_v4().to_string(),
                        ref_id: popup.id.clone(),
                        title: popup.message.clone(),
                        peer_name: popup.sender_name.clone(),
                        direction: MessageDirection::Incoming,
                        kind: popup_history_kind(&popup),
                        status: HistoryStatus::Delivered,
                        timestamp_ms: now_ms,
                        detail: if suppressed {
                            format!("已暂存待补发 · {}", popup.header_label)
                        } else {
                            format!("已弹出提醒 · {}", popup.header_label)
                        },
                    },
                );
                if let Some(first) = enqueue_popup(&mut guard, popup) {
                    if emitted_popup.is_none() {
                        emitted_popup = Some(first);
                    }
                }
            }

            // 3. Flush any previously persisted backlog (e.g. right after startup) when unsuppressed
            if emitted_popup.is_none() {
                if let Some(next) = pop_next_pending_popup(&mut guard, now_ms) {
                    emitted_popup = Some(next);
                    dirty = true;
                }
            }

            if dirty {
                if self.save_transaction(&mut guard, checkpoint).is_err() { return; }
                (emitted_popup, Some(build_snapshot(&guard)))
            } else {
                (None, None)
            }
        };

        if let Some(popup) = triggered_popup {
            let _ = self.events_tx.send(ServiceEvent::PopupTriggered(popup));
        }
        if let Some(snap) = maybe_snapshot {
            self.emit_state_changed(snap);
        }
    }

    /// Processes inbound E2EE sync messages received from `SyncTransport`.
    pub fn handle_sync_inbound(&self, inbound: SyncInbound) {
        if self.inner.lock().unwrap().persisted.device_sync.removed && matches!(&inbound, SyncInbound::DeviceSnapshot(_) | SyncInbound::StateSnapshot { .. } | SyncInbound::LiveEvent { .. }) { return; }
        let now_ms = Utc::now().timestamp_millis();
        match inbound {
            SyncInbound::ContactRequest { request_id, request } => self.handle_contact_request(request_id, request),
            SyncInbound::ContactSyncStarted => self.handle_contact_sync_started(),
            SyncInbound::ContactCaughtUp { room_id } => self.handle_contact_caught_up(room_id),
            SyncInbound::PairingRevoked { room_id } => self.handle_pairing_revoked(room_id),
            SyncInbound::DeviceSnapshot(snapshot) => self.handle_device_snapshot(snapshot),
            SyncInbound::DeviceSyncStarted => self.handle_device_sync_started(),
            SyncInbound::DeviceSyncCaughtUp => self.handle_device_caught_up(),
            SyncInbound::StatusChanged(status) => {
                if status.state != crate::domain::SyncConnectionState::Connected && !self.inner.lock().unwrap().persisted.device_sync.pairing_code.is_empty() {
                    self.handle_device_sync_started();
                }
                let snap = {
                    let mut guard = self.inner.lock().unwrap();
                    guard.sync_status = status;
                    build_snapshot(&guard)
                };
                self.emit_state_changed(snap);
            }
            SyncInbound::StateSnapshot {
                contact_id,
                room_id,
                snapshot: wire,
            } => {
                let wire = wire.with_animated_avatar();
                {
                    let inner = self.inner.lock().unwrap();
                    if !inner.persisted.contacts.iter().any(|c| c.id == contact_id && !c.is_self && contact_requests::validates_approval(c, wire.contact_approval.as_ref())) ||
                        !crate::validation::valid_custom_avatar(&wire.sender_custom_avatar_url) { return; }
                    if wire.sender_user_id.as_deref() == Some(inner.persisted.device_sync.user_id.as_str()) || inner.persisted.device_sync.members.contains_key(&wire.sender_device_id) { return; }
                }
                let (new_popup, app_snapshot, outgoing_acked, accepted_request, dismissed) = {
                    let mut guard = self.inner.lock().unwrap();
                    if guard.persisted.device_sync.removed || !guard.persisted.contacts.iter().any(|c| c.id == contact_id &&
                        room_subscription_for_contact(c).map_or(false, |r| r.room_id == room_id) &&
                        contact_requests::validates_approval(c, wire.contact_approval.as_ref())) { return; }
                    if wire.sender_user_id.as_deref() == Some(guard.persisted.device_sync.user_id.as_str()) || guard.persisted.device_sync.members.contains_key(&wire.sender_device_id) { return; }
                    let checkpoint = guard.clone();
                    let auto_expand = guard.persisted.preferences.auto_expand_popup;
                    let unacked_before = guard.persisted.instant_pings.iter().filter(|p| p.direction == MessageDirection::Outgoing && p.acknowledged_at_ms.is_none()).count();

                    let accepted = if wire.backlog_only { None } else {
                        remember_contact_nickname(&mut guard.persisted, &contact_id, &wire.sender_name, wire.updated_at_ms, now_ms);
                        // Sync the peer's own avatar & DND status live onto the local contact card.
                        if let Some(c) = guard
                            .persisted
                            .contacts
                            .iter_mut()
                            .find(|c| c.id == contact_id && !c.is_self)
                        {
                            if !wire.sender_avatar_id.trim().is_empty() {
                                c.avatar_id = wire.sender_avatar_id.clone();
                            }
                            c.custom_avatar_url = wire.sender_custom_avatar_url.clone();
                            c.remote_dnd_enabled = wire.sender_dnd_enabled;
                            c.avatar_synced = true;
                        }
                        // A pending contact is released only by its authenticated, request-bound approval.
                        contact_requests::mark_request_accepted(&mut guard, &contact_id, &wire.sender_name,
                            &wire.sender_avatar_id, &wire.sender_custom_avatar_url, wire.contact_approval.as_ref(), now_ms)
                    };

                    let contact_name = contact_label(&guard.persisted, &contact_id, &wire.sender_name);

                    // Record-level versions prevent one computer's older snapshot from erasing
                    // reminders written on another computer. Legacy snapshots are scoped to their sender.
                    if !wire.backlog_only {
                        let versioned = !wire.reminder_versions.is_empty() || !wire.deleted_reminders.is_empty();
                        if !versioned {
                            let ids: HashSet<_> = wire.reminders.iter().map(|r| r.id.clone()).collect();
                            let protected = guard.persisted.peer_reminder_versions.clone();
                            guard.persisted.reminders.retain(|r| !(r.direction == MessageDirection::Incoming &&
                                r.target_contact_id == contact_id && r.sender_device_id == wire.sender_device_id &&
                                !ids.contains(&r.id) && !protected.contains_key(&format!("{}:{}", contact_id, r.id))));
                        }
                        for (id, version) in &wire.deleted_reminders {
                            let key = format!("{contact_id}:{id}");
                            if guard.persisted.peer_reminder_versions.get(&key).map_or(true, |old| version > old) {
                                guard.persisted.reminders.retain(|r| !(r.id == *id && r.target_contact_id == contact_id && r.direction == MessageDirection::Incoming));
                                guard.persisted.peer_reminder_versions.insert(key, version.clone());
                            }
                        }
                        for wrem in wire.reminders {
                            if guard.persisted.reminders.iter().any(|r| r.id == wrem.id && (r.target_contact_id != contact_id || r.direction != MessageDirection::Incoming)) { continue; }
                            let version = wire.reminder_versions.get(&wrem.id).cloned().unwrap_or(device_sync::RecordVersion {
                                counter: wrem.updated_at_ms.max(0) as u64, device_id: wire.sender_device_id.clone(),
                            });
                            let key = format!("{}:{}", contact_id, wrem.id);
                            if guard.persisted.peer_reminder_versions.get(&key).map_or(false, |old| *old >= version) { continue; }
                            let old = guard.persisted.reminders.iter().find(|r| r.id == wrem.id && r.target_contact_id == contact_id && r.schedule == wrem.schedule);
                            let last_fired_slot = old.and_then(|r| r.last_fired_slot.clone());
                            let snoozed_until_ms = old.and_then(|r| r.snoozed_until_ms);
                            let once = matches!(wrem.schedule, ScheduleRule::Once { .. });
                            if !wrem.enabled {
                                let fired_once = if once { last_fired_slot.clone() } else { None };
                                reminder_queue::cancel_pending_occurrences(&mut guard, &wrem.id, fired_once, now_ms);
                            }
                            let enabled = wrem.enabled && !(once && last_fired_slot.is_some());
                            guard.persisted.reminders.retain(|r| !(r.id == wrem.id && r.target_contact_id == contact_id && r.direction == MessageDirection::Incoming));
                            guard.persisted.reminders.push(Reminder {
                                id: wrem.id, title: wrem.title, sender_device_id: wire.sender_device_id.clone(),
                                sender_name: contact_name.clone(), sender_avatar_id: wire.sender_avatar_id.clone(),
                                sender_custom_avatar_url: wire.sender_custom_avatar_url.clone(), target_contact_id: contact_id.clone(),
                                target_name: contact_name.clone(), direction: MessageDirection::Incoming, schedule: wrem.schedule,
                                enabled, created_at_ms: wrem.created_at_ms, updated_at_ms: wrem.updated_at_ms,
                                last_fired_slot, snoozed_until_ms,
                            });
                            guard.persisted.peer_reminder_versions.insert(key, version);
                        }
                        for receipt in wire.notification_receipts {
                            if peer_receipt_history_kind(&guard.persisted, &contact_id, &receipt.ref_id, &receipt.source_kind).is_some() {
                                devices::merge_peer_receipt(&mut guard.persisted, receipt);
                            }
                        }
                    }
                    let orphaned = pairing::clear_orphaned_active(&mut guard);
                    let dismissed = reconcile_receipts(&mut guard, now_ms) || orphaned;

                    // Merge ALL unseen offline pings from snapshot in chronological order (no 24h cutoff)
                    let mut seen: HashSet<String> =
                        guard.persisted.seen_remote_ping_ids.iter().cloned().collect();
                    seen.extend(guard.persisted.instant_pings.iter().map(|p| p.id.clone()));
                    let suppressed = is_suppressed(&guard);
                    let mut unseen_pings: Vec<WireInstantPing> = wire
                        .recent_pings
                        .into_iter()
                        .filter(|ping| {
                            if seen.insert(ping.id.clone()) { return true; }
                            enrich_contact_reply(&mut guard, &contact_id, ping);
                            false
                        })
                        .collect();
                    unseen_pings.sort_by_key(|p| p.created_at_ms);

                    let mut first_emitted_popup = None;
                    let mut accepted_request = None;
                    if let Some((notice, pending)) = accepted {
                        first_emitted_popup = enqueue_popup(&mut guard, notice);
                        accepted_request = Some(pending);
                    }

                    for wping in unseen_pings {
                        seen.insert(wping.id.clone());
                        guard.persisted.seen_remote_ping_ids.push(wping.id.clone());
                        let reply_to_id = sanitize_reply_id(wping.reply_to_id);
                        let reply_to_message = sanitize_reply_message(wping.reply_to_message);

                        let incoming_ping = InstantPing {
                            id: wping.id.clone(),
                            content: wping.content.clone(),
                            sender_device_id: wire.sender_device_id.clone(),
                            sender_name: contact_name.clone(),
                            sender_avatar_id: wire.sender_avatar_id.clone(),
                            sender_custom_avatar_url: wire.sender_custom_avatar_url.clone(),
                            target_contact_id: contact_id.clone(),
                            target_name: guard.persisted.profile.display_name.clone(),
                            direction: MessageDirection::Incoming,
                            created_at_ms: wping.created_at_ms,
                            acknowledged_at_ms: None,
                            snoozed_until_ms: None,
                            reply_to_id,
                            reply_to_message: reply_to_message.clone(),
                        };
                        guard.persisted.instant_pings.insert(0, incoming_ping);

                        push_history(
                            &mut guard.persisted.history,
                            HistoryEntry {
                                id: uuid::Uuid::new_v4().to_string(),
                                ref_id: wping.id.clone(),
                                title: wping.content.clone(),
                                peer_name: contact_name.clone(),
                                direction: MessageDirection::Incoming,
                                kind: HistoryKind::Instant,
                                status: HistoryStatus::Delivered,
                                timestamp_ms: now_ms,
                                detail: match (suppressed, reply_to_message.as_deref()) {
                                    (true, Some(orig)) => format!("已暂存待补发 · 来自 {contact_name} · 回复 {orig}"),
                                    (true, None) => format!("已暂存待补发 · 来自 {contact_name}"),
                                    (false, Some(orig)) => format!("来自 {contact_name} · 回复 {orig}"),
                                    (false, None) => format!("收到来自 {contact_name} 的即时消息"),
                                },
                            },
                        );

                        let payload = PopupPayload {
                            id: wping.id,
                                occurrence_key: None,
                            source_kind: PopupSourceKind::InstantPing,
                            header_label: popup_header_for_ping(
                                &contact_name,
                                reply_to_message.as_deref(),
                                false,
                            ),
                            message: wping.content,
                            avatar_id: wire.sender_avatar_id.clone(),
                            custom_avatar_url: wire.sender_custom_avatar_url.clone(),
                            sender_name: contact_name.clone(),
                            created_at_ms: wping.created_at_ms,
                            is_snooze_followup: false,
                            origin_contact_id: Some(contact_id.clone()),
                            auto_expand,
                            is_preview: false,
                            is_default_preview: false,
                            queued_remaining: 0,
                            is_daily_reminder: false,
                            relation: None,
                            reply_to_message,
                        };
                        if let Some(emitted) = enqueue_popup(&mut guard, payload) {
                            if first_emitted_popup.is_none() {
                                first_emitted_popup = Some(emitted);
                            }
                        }
                    }

                    if dismissed && first_emitted_popup.is_none() {
                        first_emitted_popup = pop_next_pending_popup(&mut guard, now_ms);
                    }
                    // Ensure the first emitted popup reflects the final backlog count after all unseen pings are enqueued
                    let remaining_len = pending_popup_count(&guard.persisted);
                    if let Some(ref mut first) = first_emitted_popup {
                        first.queued_remaining = remaining_len;
                        if let Some(ref mut active) = guard.active_popup {
                            active.queued_remaining = remaining_len;
                        }
                    }

                    reconcile_receipts(&mut guard, now_ms);
                    let outgoing_acked = unacked_before > guard.persisted.instant_pings.iter().filter(|p| p.direction == MessageDirection::Outgoing && p.acknowledged_at_ms.is_none()).count();
                    trim_seen_ids(&mut guard.persisted.seen_remote_ping_ids);
                    guard.sync_status.last_sync_ms = Some(now_ms);
                    if self.save_transaction(&mut guard, checkpoint).is_err() { return; }
                    (first_emitted_popup, build_snapshot(&guard), outgoing_acked, accepted_request, dismissed)
                };

                if dismissed { let _ = self.events_tx.send(ServiceEvent::PopupDismissed); }
                if accepted_request.is_some() { self.publish_pending_contact_requests(); }
                if outgoing_acked || accepted_request.is_some() { self.publish_room_state_by_id(&contact_id); }
                if let Some(popup) = new_popup {
                    let _ = self.events_tx.send(ServiceEvent::PopupTriggered(popup));
                }
                self.emit_state_changed(app_snapshot);
            }
            SyncInbound::LiveEvent { contact_id, room_id, event } => {
                let event = event.with_animated_avatar();
                {
                    let inner = self.inner.lock().unwrap();
                    if !inner.persisted.contacts.iter().any(|c| c.id == contact_id && !c.is_self && c.pending_request.is_none() && !c.pairing_secret.trim().is_empty()) { return; }
                    let avatar = match &event {
                        WireLiveEvent::InstantPing { sender_custom_avatar_url, .. } | WireLiveEvent::ProfileUpdated { sender_custom_avatar_url, .. } => Some(sender_custom_avatar_url),
                        _ => None,
                    };
                    if avatar.map_or(false, |a| !crate::validation::valid_custom_avatar(a)) { return; }
                }
                if devices::own_contact_event(&self.inner.lock().unwrap(), &event) { return; }
                let (new_popup, app_snapshot, room_to_republish) = {
                    let mut guard = self.inner.lock().unwrap();
                    if guard.persisted.device_sync.removed || !guard.persisted.contacts.iter().any(|c| c.id == contact_id && c.pending_request.is_none() &&
                        room_subscription_for_contact(c).map_or(false, |r| r.room_id == room_id)) || devices::own_contact_event(&guard, &event) { return; }
                    let checkpoint = guard.clone();
                    let auto_expand = guard.persisted.preferences.auto_expand_popup;
                    let suppressed = is_suppressed(&guard);
                    let mut popup = None;
                    let mut republish_room = None;
                    match event {
                        WireLiveEvent::InstantPing {
                            sender_user_id: _,
                            sender_device_id,
                            sender_name,
                            sender_avatar_id,
                            sender_custom_avatar_url,
                            sender_animated_avatar_url: _,
                            ping,
                        } => {
                            remember_contact_nickname(&mut guard.persisted, &contact_id, &sender_name, ping.created_at_ms, now_ms);
                            let sender_name = contact_label(&guard.persisted, &contact_id, &sender_name);
                            // Keep peer avatar fresh even from live instant pings.
                            if let Some(c) = guard
                                .persisted
                                .contacts
                                .iter_mut()
                                .find(|c| c.id == contact_id && !c.is_self)
                            {
                                if !sender_avatar_id.trim().is_empty() {
                                    c.avatar_id = sender_avatar_id.clone();
                                }
                                c.custom_avatar_url = sender_custom_avatar_url.clone();
                                c.avatar_synced = true;
                            }

                            if !guard.persisted.seen_remote_ping_ids.contains(&ping.id) && !guard.persisted.instant_pings.iter().any(|p| p.id == ping.id) {
                                guard.persisted.seen_remote_ping_ids.push(ping.id.clone());
                                trim_seen_ids(&mut guard.persisted.seen_remote_ping_ids);

                                let my_display_name = guard.persisted.profile.display_name.clone();
                                let reply_to_id = sanitize_reply_id(ping.reply_to_id);
                                let reply_to_message = sanitize_reply_message(ping.reply_to_message);
                                guard.persisted.instant_pings.insert(
                                    0,
                                    InstantPing {
                                        id: ping.id.clone(),
                                        content: ping.content.clone(),
                                        sender_device_id,
                                        sender_name: sender_name.clone(),
                                        sender_avatar_id: sender_avatar_id.clone(),
                                        sender_custom_avatar_url: sender_custom_avatar_url.clone(),
                                        target_contact_id: contact_id.clone(),
                                        target_name: my_display_name,
                                        direction: MessageDirection::Incoming,
                                        created_at_ms: ping.created_at_ms,
                                        acknowledged_at_ms: None,
                                        snoozed_until_ms: None,
                                        reply_to_id,
                                        reply_to_message: reply_to_message.clone(),
                                    },
                                );

                                push_history(
                                    &mut guard.persisted.history,
                                    HistoryEntry {
                                        id: uuid::Uuid::new_v4().to_string(),
                                        ref_id: ping.id.clone(),
                                        title: ping.content.clone(),
                                        peer_name: sender_name.clone(),
                                        direction: MessageDirection::Incoming,
                                        kind: HistoryKind::Instant,
                                        status: HistoryStatus::Delivered,
                                        timestamp_ms: now_ms,
                                        detail: match (suppressed, reply_to_message.as_deref()) {
                                            (true, Some(orig)) => format!("已暂存待补发 · 来自 {sender_name} · 回复 {orig}"),
                                            (true, None) => format!("已暂存待补发 · 来自 {sender_name}"),
                                            (false, Some(orig)) => format!("来自 {sender_name} · 回复 {orig}"),
                                            (false, None) => format!("来自 {sender_name}"),
                                        },
                                    },
                                );

                                let payload = PopupPayload {
                                    id: ping.id,
                                occurrence_key: None,
                                    source_kind: PopupSourceKind::InstantPing,
                                    header_label: popup_header_for_ping(
                                        &sender_name,
                                        reply_to_message.as_deref(),
                                        false,
                                    ),
                                    message: ping.content,
                                    avatar_id: sender_avatar_id,
                                    custom_avatar_url: sender_custom_avatar_url,
                                    sender_name,
                                    created_at_ms: ping.created_at_ms,
                                    is_snooze_followup: false,
                                    origin_contact_id: Some(contact_id),
                                    auto_expand,
                                    is_preview: false,
                                    is_default_preview: false,
                                    queued_remaining: 0,
                                    is_daily_reminder: false,
                                    relation: None,
                                    reply_to_message,
                                };
                                popup = enqueue_popup(&mut guard, payload);
                            } else {
                                enrich_contact_reply(&mut guard, &contact_id, &ping);
                            }
                        }
                        WireLiveEvent::ProfileUpdated {
                            sender_user_id: _,
                            sender_name,
                            sender_avatar_id,
                            sender_custom_avatar_url,
                            sender_dnd_enabled,
                            updated_at_ms,
                            ..
                        } => {
                            remember_contact_nickname(&mut guard.persisted, &contact_id, &sender_name, updated_at_ms, now_ms);
                            if let Some(c) = guard
                                .persisted
                                .contacts
                                .iter_mut()
                                .find(|c| c.id == contact_id && !c.is_self)
                            {
                                if !sender_avatar_id.trim().is_empty() {
                                    c.avatar_id = sender_avatar_id.clone();
                                }
                                c.custom_avatar_url = sender_custom_avatar_url.clone();
                                c.remote_dnd_enabled = sender_dnd_enabled;
                                c.avatar_synced = true;
                            }
                            for rem in &mut guard.persisted.reminders {
                                if rem.direction == MessageDirection::Incoming
                                    && rem.target_contact_id == contact_id
                                {
                                    if !sender_avatar_id.trim().is_empty() {
                                        rem.sender_avatar_id = sender_avatar_id.clone();
                                    }
                                    rem.sender_custom_avatar_url = sender_custom_avatar_url.clone();
                                }
                            }
                        }
                        WireLiveEvent::Ack {
                            sender_user_id: _,
                            ref_id,
                            source_kind,
                            occurrence_key,
                            responder_name,
                            timestamp_ms,
                        } => {
                            let source_kind = source_kind.unwrap_or(PopupSourceKind::InstantPing);
                            let Some(history_kind) = peer_receipt_history_kind(&guard.persisted, &contact_id, &ref_id, &source_kind) else { return; };
                            let responder_name = contact_label(&guard.persisted, &contact_id, &responder_name);
                            let changed = devices::merge_peer_receipt(&mut guard.persisted, device_sync::NotificationReceipt {
                                ref_id: ref_id.clone(), source_kind, occurrence_key,
                                status: ReceiptStatus::Acknowledged, timestamp_ms, snoozed_until_ms: None,
                            });
                            if !changed { return; }
                            reconcile_receipts(&mut guard, now_ms);
                            let acked_outgoing = history_kind == HistoryKind::Instant;
                            push_history(
                                &mut guard.persisted.history,
                                HistoryEntry {
                                    id: uuid::Uuid::new_v4().to_string(),
                                    ref_id,
                                    title: format!("{responder_name} 已点击「知道啦」"),
                                    peer_name: responder_name,
                                    direction: MessageDirection::Outgoing,
                                    kind: history_kind,
                                    status: HistoryStatus::Acknowledged,
                                    timestamp_ms,
                                    detail: "对方已确认收到".to_string(),
                                },
                            );
                            if acked_outgoing {
                                republish_room =
                                    build_room_state_for_contact(&guard.persisted, &contact_id);
                            }
                        }
                        WireLiveEvent::Snooze {
                            sender_user_id: _,
                            ref_id,
                            source_kind,
                            occurrence_key,
                            responder_name,
                            snoozed_until_ms,
                            snooze_minutes,
                        } => {
                            let source_kind = source_kind.unwrap_or(PopupSourceKind::InstantPing);
                            let Some(history_kind) = peer_receipt_history_kind(&guard.persisted, &contact_id, &ref_id, &source_kind) else { return; };
                            let responder_name = contact_label(&guard.persisted, &contact_id, &responder_name);
                            let changed = devices::merge_peer_receipt(&mut guard.persisted, device_sync::NotificationReceipt {
                                ref_id: ref_id.clone(), source_kind, occurrence_key,
                                status: ReceiptStatus::Snoozed, timestamp_ms: now_ms, snoozed_until_ms: Some(snoozed_until_ms),
                            });
                            if !changed { return; }
                            reconcile_receipts(&mut guard, now_ms);
                            let minutes = snooze_minutes.filter(|m| (1..=120).contains(m)).unwrap_or_else(||
                                snoozed_until_ms.saturating_sub(now_ms).saturating_add(59_999).div_euclid(60_000).clamp(1, 120));
                            push_history(
                                &mut guard.persisted.history,
                                HistoryEntry {
                                    id: uuid::Uuid::new_v4().to_string(),
                                    ref_id,
                                    title: format!("{responder_name} 选择了稍后 {minutes} 分钟"),
                                    peer_name: responder_name,
                                    direction: MessageDirection::Outgoing,
                                    kind: history_kind,
                                    status: HistoryStatus::Snoozed,
                                    timestamp_ms: now_ms,
                                    detail: format!(
                                        "将于 {} 再次提醒",
                                        Local
                                            .timestamp_millis_opt(snoozed_until_ms)
                                            .single()
                                            .map(|d| d.format("%H:%M").to_string())
                                            .unwrap_or_else(|| format!("{minutes} 分钟后"))
                                    ),
                                },
                            );
                        }
                    }

                    guard.sync_status.last_sync_ms = Some(now_ms);
                    if self.save_transaction(&mut guard, checkpoint).is_err() { return; }
                    (popup, build_snapshot(&guard), republish_room)
                };

                if let Some((room, state)) = room_to_republish {
                    self.transport.publish_state(room, state);
                }
                if let Some(popup) = new_popup {
                    let _ = self.events_tx.send(ServiceEvent::PopupTriggered(popup));
                }
                self.emit_state_changed(app_snapshot);
            }
        }
    }

    pub fn reconfigure_sync_transport(&self) {
        let (settings, device_id, rooms) = {
            let mut guard = self.inner.lock().unwrap();
            let mut rooms: Vec<RoomSubscription> = guard
                .persisted
                .contacts
                .iter()
                .filter(|c| !c.is_self)
                .filter_map(room_subscription_for_contact)
                .collect();
            if let Some(room) = device_sync::device_room(&guard.persisted) { rooms.push(room); }
            if let Some(room) = contact_requests::inbox_room(&guard.persisted.profile.friend_code) { rooms.push(room); }
            for (room_id, secret) in &guard.persisted.revoked_pairings {
                if let Ok(keys)=derive_room_keys(secret) { rooms.push(RoomSubscription{contact_id:format!("{}{room_id}",crate::sync::REVOKED_PAIRING_PREFIX),room_id:keys.room_id,enc_key:keys.enc_key}); }
            }
            if self.transport.contact_preflight_enabled() { guard.contact_waiting=guard.persisted.contacts.iter().filter_map(room_subscription_for_contact).map(|r|r.room_id).collect(); }
            if guard.persisted.device_sync.removed { rooms.clear(); }
            (
                guard.persisted.sync_settings.clone(),
                guard.persisted.profile.device_id.clone(),
                rooms,
            )
        };
        self.transport.reconfigure(settings, device_id, rooms);
        self.publish_device_state(true);
    }

    pub fn publish_all_room_states(&self) {
        let rooms_to_publish: Vec<_> = {
            let guard = self.inner.lock().unwrap();
            if guard.persisted.device_sync.removed { return; }
            guard
                .persisted
                .contacts
                .iter()
                .filter(|c| !c.is_self)
                .filter_map(|c| build_room_state_for_contact(&guard.persisted, &c.id))
                .collect()
        };
        for (room, state) in rooms_to_publish {
            self.transport.publish_state(room, state);
        }
    }

    fn publish_room_state_by_id(&self, contact_id: &str) {
        let maybe = {
            let guard = self.inner.lock().unwrap();
            build_room_state_for_contact(&guard.persisted, contact_id)
        };
        if let Some((room, state)) = maybe {
            self.transport.publish_state(room, state);
        }
    }
}

fn room_subscription_for_contact(contact: &Contact) -> Option<RoomSubscription> {
    if contact.is_self || contact.pairing_secret.trim().is_empty() {
        return None;
    }
    let keys = derive_room_keys(&contact.pairing_secret).ok()?;
    Some(RoomSubscription {
        contact_id: contact.id.clone(),
        room_id: keys.room_id,
        enc_key: keys.enc_key,
    })
}

fn notification_target_contact_id<'a>(state: &'a PersistedState, popup: &PopupPayload) -> Option<&'a str> {
    match popup.source_kind {
        PopupSourceKind::InstantPing => state.instant_pings.iter()
            .find(|ping| ping.id == popup.id && ping.content == popup.message && ping.direction != MessageDirection::Outgoing)
            .map(|ping| ping.target_contact_id.as_str()),
        PopupSourceKind::ScheduledReminder => state.reminders.iter()
            .find(|reminder| reminder.id == popup.id && reminder.direction != MessageDirection::Outgoing)
            .map(|reminder| reminder.target_contact_id.as_str()),
        PopupSourceKind::ContactRequest | PopupSourceKind::ContactAccepted
        | PopupSourceKind::UpdateAvailable | PopupSourceKind::UpdateReady => None,
    }
}

fn enrich_contact_reply(inner: &mut InnerState, contact_id: &str, wire: &WireInstantPing) {
    if wire.reply_to_id.is_none() && wire.reply_to_message.is_none() { return; }
    let Some(ping) = inner.persisted.instant_pings.iter_mut().find(|ping| {
        ping.id == wire.id && ping.created_at_ms == wire.created_at_ms && ping.content == wire.content
            && ping.direction == MessageDirection::Incoming && ping.target_contact_id == contact_id
    }) else { return; };
    if ping.reply_to_id.is_none() { ping.reply_to_id = sanitize_reply_id(wire.reply_to_id.clone()); }
    if ping.reply_to_message.is_some() { return; }
    let Some(quote) = sanitize_reply_message(wire.reply_to_message.clone()) else { return; };
    ping.reply_to_message = Some(quote.clone());
    for popup in inner.persisted.pending_popups.iter_mut().chain(inner.active_popup.iter_mut())
        .filter(|popup| !popup.is_preview && popup.source_kind == PopupSourceKind::InstantPing && popup.id == wire.id) {
        popup.header_label = popup_header_for_ping(&popup.sender_name, Some(&quote), popup.is_snooze_followup);
        popup.reply_to_message = Some(quote.clone());
    }
}

fn build_room_state_for_contact(
    persisted: &PersistedState,
    contact_id: &str,
) -> Option<(RoomSubscription, WireStateSnapshot)> {
    let contact = persisted.contacts.iter().find(|c| c.id == contact_id)?;
    if contact.pending_request.is_some() { return None; }
    let room = room_subscription_for_contact(contact)?;
    let now_ms = Utc::now().timestamp_millis();

    let reminders: Vec<WireReminder> = persisted
        .reminders
        .iter()
        .filter(|r| r.direction == MessageDirection::Outgoing && r.target_contact_id == contact_id)
        .map(|r| WireReminder {
            id: r.id.clone(),
            title: r.title.clone(),
            schedule: r.schedule.clone(),
            enabled: r.enabled,
            created_at_ms: r.created_at_ms,
            updated_at_ms: r.updated_at_ms,
        })
        .collect();

    let outgoing: Vec<_> = persisted
        .instant_pings
        .iter()
        .filter(|p| p.direction == MessageDirection::Outgoing && p.target_contact_id == contact_id)
        .collect();
    let to_wire = |p: &InstantPing| WireInstantPing {
            id: p.id.clone(),
            content: p.content.clone(),
            created_at_ms: p.created_at_ms,
            reply_to_id: p.reply_to_id.clone(),
            reply_to_message: p.reply_to_message.clone(),
    };
    let recent_pings: Vec<_> = outgoing.iter().copied().filter(|p| p.acknowledged_at_ms.is_none())
        .take(MAX_SNAPSHOT_UNACKED_PINGS).map(to_wire).collect();
    let primary_ids: HashSet<_> = recent_pings.iter().map(|p| p.id.as_str()).collect();
    // Stable oldest-first positions include acknowledged messages. Empty pages
    // let the transport clear obsolete retained publications even after restart.
    let ordered: Vec<_> = outgoing.into_iter().rev().collect();
    let backlog_pages = ordered.chunks(MAX_SNAPSHOT_UNACKED_PINGS)
        .map(|chunk| chunk.iter().copied().filter(|p| p.acknowledged_at_ms.is_none() && !primary_ids.contains(p.id.as_str()))
            .map(to_wire).collect())
        .collect();

    let (sender_custom_avatar_url, sender_animated_avatar_url) =
        crate::validation::split_animated_avatar(&persisted.profile.custom_avatar_url);
    let mut deleted_reminders = persisted.reminder_scope_tombstones.get(contact_id).cloned().unwrap_or_default();
    for (key, revision) in &persisted.device_sync.revisions {
        let Some(id) = key.strip_prefix("reminder:") else { continue; };
        if revision.digest.is_none() && revision.contact_scope.as_deref() == Some(contact_id) {
            let current = deleted_reminders.entry(id.to_owned()).or_default();
            if revision.version > *current { *current = revision.version.clone(); }
        }
    }
    let snapshot = WireStateSnapshot {
        contact_approval: contact.request_approval.clone(),
        sender_user_id: Some(persisted.device_sync.user_id.clone()),
        notification_receipts: persisted.notification_receipts.iter().filter(|receipt| persisted.instant_pings.iter().any(|p| p.id == receipt.ref_id && p.target_contact_id == contact_id) || persisted.reminders.iter().any(|r| r.id == receipt.ref_id && r.target_contact_id == contact_id)).cloned().collect(),
        reminder_versions: persisted.device_sync.revisions.iter().filter_map(|(key, rev)| key.strip_prefix("reminder:").filter(|_| rev.digest.is_some() && rev.contact_scope.as_deref() == Some(contact_id)).map(|id| (id.to_string(), rev.version.clone()))).collect(),
        deleted_reminders,
        sender_device_id: persisted.profile.device_id.clone(),
        sender_name: persisted.profile.display_name.clone(),
        sender_avatar_id: persisted.profile.avatar_id.clone(),
        sender_custom_avatar_url,
        sender_animated_avatar_url,
        sender_dnd_enabled: persisted.preferences.dnd_enabled,
        reminders,
        recent_pings,
        updated_at_ms: now_ms,
        backlog_pages,
        backlog_only: false,
    };

    Some((room, snapshot))
}

fn popup_history_kind(popup: &PopupPayload) -> HistoryKind {
    match popup.source_kind {
        PopupSourceKind::ScheduledReminder if popup.is_daily_reminder => HistoryKind::Daily,
        PopupSourceKind::ScheduledReminder => HistoryKind::Once,
        _ => HistoryKind::Instant,
    }
}

/// Accept receipts only for records sent to this contact. Use the stored
/// reminder schedule to derive the history category rather than the wire kind.
fn peer_receipt_history_kind(state: &PersistedState, contact_id: &str, ref_id: &str, kind: &PopupSourceKind) -> Option<HistoryKind> {
    match kind {
        PopupSourceKind::InstantPing => state.instant_pings.iter()
            .any(|ping| ping.id == ref_id && ping.target_contact_id == contact_id && ping.direction == MessageDirection::Outgoing)
            .then_some(HistoryKind::Instant),
        PopupSourceKind::ScheduledReminder => state.reminders.iter()
            .find(|reminder| reminder.id == ref_id && reminder.target_contact_id == contact_id && reminder.direction == MessageDirection::Outgoing)
            .map(|reminder| match reminder.schedule {
                ScheduleRule::Daily { .. } => HistoryKind::Daily,
                ScheduleRule::Once { .. } => HistoryKind::Once,
            }),
        PopupSourceKind::ContactRequest | PopupSourceKind::ContactAccepted
        | PopupSourceKind::UpdateAvailable | PopupSourceKind::UpdateReady => None,
    }
}

/// Resolve the user's remark first, then the nickname shared by the peer.
fn contact_label(state: &PersistedState, contact_id: &str, fallback: &str) -> String {
    state.contacts.iter().find(|c| c.id == contact_id && !c.is_self)
        .filter(|c| c.name_is_remark || c.peer_nickname.is_some())
        .map(|c| c.name.trim()).filter(|name| !name.is_empty())
        .map_or_else(|| fallback.to_string(), str::to_string)
}

fn remember_contact_nickname(state: &mut PersistedState, contact_id: &str, name: &str, updated_at_ms: i64, now_ms: i64) {
    let cutoff = now_ms.saturating_add(MAX_NICKNAME_CLOCK_SKEW_MS);
    if updated_at_ms > cutoff { return; }
    let Some(contact) = state.contacts.iter_mut().find(|c| c.id == contact_id && !c.is_self) else { return; };
    if let Some(previous) = &mut contact.peer_nickname {
        if previous.updated_at_ms > cutoff { previous.updated_at_ms = i64::MIN; }
    }
    if contact.remember_nickname(name, updated_at_ms) {
        let label = contact.name.clone();
        relabel_incoming(state, contact_id, &label);
    }
}

/// Stored incoming reminders and pings follow the contact's effective name.
fn relabel_incoming(state: &mut PersistedState, contact_id: &str, name: &str) {
    for r in state.reminders.iter_mut().filter(|r| r.direction == MessageDirection::Incoming && r.target_contact_id == contact_id) {
        r.sender_name = name.to_string();
    }
    for p in state.instant_pings.iter_mut().filter(|p| p.direction == MessageDirection::Incoming && p.target_contact_id == contact_id) {
        p.sender_name = name.to_string();
    }
    for popup in state.pending_popups.iter_mut().filter(|p| p.origin_contact_id.as_deref() == Some(contact_id)) {
        match popup.source_kind {
            PopupSourceKind::InstantPing => {
                popup.sender_name = name.to_string();
                popup.header_label = popup_header_for_ping(
                    name,
                    popup.reply_to_message.as_deref(),
                    popup.is_snooze_followup,
                );
            }
            PopupSourceKind::ScheduledReminder => popup.sender_name = name.to_string(),
            _ => {}
        }
    }
}

fn build_profile_live_event(persisted: &PersistedState, now_ms: i64) -> WireLiveEvent {
    let (sender_custom_avatar_url, sender_animated_avatar_url) =
        crate::validation::split_animated_avatar(&persisted.profile.custom_avatar_url);
    WireLiveEvent::ProfileUpdated {
        sender_user_id: Some(persisted.device_sync.user_id.clone()),
        sender_device_id: persisted.profile.device_id.clone(),
        sender_name: persisted.profile.display_name.clone(),
        sender_avatar_id: persisted.profile.avatar_id.clone(),
        sender_custom_avatar_url,
        sender_animated_avatar_url,
        sender_dnd_enabled: persisted.preferences.dnd_enabled,
        updated_at_ms: now_ms,
    }
}

fn default_avatar_for_relation(relation: &RelationKind) -> &'static str {
    match relation {
        RelationKind::SelfUser => "girl_warm",
        RelationKind::Partner => "boy_beanie",
        RelationKind::Family => "family_elder",
        RelationKind::Friend => "bestie_star",
    }
}

/// Contact IDs can be reused during device enrollment. A draft can detect a
/// different peer under the same ID without receiving a room credential.
fn recipient_token(contact: &Contact) -> String {
    static SALT: OnceLock<[u8; 32]> = OnceLock::new();
    let mut hash = Sha256::new();
    hash.update(SALT.get_or_init(rand::random));
    hash.update((contact.id.len() as u64).to_le_bytes());
    hash.update(contact.id.as_bytes());
    hash.update(contact.pairing_secret.trim().as_bytes());
    hex::encode(hash.finalize())
}

fn check_recipient(contact: &Contact, expected: Option<&str>) -> Result<(), String> {
    if expected.is_some_and(|expected| expected != recipient_token(contact)) {
        return Err("recipient_changed".into());
    }
    Ok(())
}

fn build_snapshot(inner: &InnerState) -> AppStateSnapshot {
    let now_local = Local::now().naive_local();
    let reminders = inner
        .persisted
        .reminders
        .iter()
        .map(|r| {
            let next_dt = next_trigger_local(r, now_local);
            let next_trigger_label = next_dt.map(|dt| format_trigger_label(dt, now_local));
            let next_trigger_ms = next_dt
                .and_then(|dt| Local.from_local_datetime(&dt).earliest())
                .map(|dt| dt.timestamp_millis());
            ReminderView {
                reminder: r.clone(),
                next_trigger_label,
                next_trigger_ms,
            }
        })
        .collect();

    AppStateSnapshot {
        device_sync: device_sync::view(&inner.persisted, inner.devices_ready),
        profile: inner.persisted.profile.clone(),
        contacts: inner.persisted.contacts.iter().cloned().map(|mut c| {
            if let Some(pending) = c.pending_request.as_mut() { pending.secure = None; }
            c.request_approval = None;
            c
        }).collect(),
        recipient_tokens: inner.persisted.contacts.iter().map(|contact| (contact.id.clone(), recipient_token(contact))).collect(),
        reminders,
        instant_pings: inner.persisted.instant_pings.clone(),
        history: inner.persisted.history.clone(),
        sync_settings: inner.persisted.sync_settings.clone(),
        sync_status: inner.sync_status.clone(),
        autostart_enabled: inner.persisted.autostart_enabled,
        preferences: inner.persisted.preferences.clone(),
        app_version: inner.update_status.current_version.clone(),
        update_status: inner.update_status.clone(),
        active_popup: inner.active_popup.clone(),
        timezone_label: local_timezone_label(),
        contact_requests: {
            let mut list: Vec<crate::domain::ContactRequestView> = inner.persisted.contact_requests.iter().map(Into::into).collect();
            list.sort_by_key(|r| std::cmp::Reverse(r.received_at_ms));
            list
        },
    }
}

fn is_suppressed(inner: &InnerState) -> bool {
    inner.persisted.device_sync.removed || !inner.contact_waiting.is_empty() || inner.persisted.preferences.dnd_enabled || inner.runtime_suppressed ||
        (!inner.persisted.device_sync.pairing_code.is_empty() &&
            (inner.persisted.device_sync.joining || (inner.persisted.device_sync.members.len() > 1 && !inner.devices_ready)))
}

fn can_present_popup(inner: &InnerState, popup: &PopupPayload) -> bool {
    if popup.source_kind.is_update_notice() {
        return !inner.persisted.device_sync.removed && !inner.persisted.preferences.dnd_enabled && !inner.runtime_suppressed;
    }
    if !is_suppressed(inner) { return true; }
    !inner.persisted.sync_settings.enabled && !inner.persisted.device_sync.removed && !inner.persisted.preferences.dnd_enabled
        && !inner.runtime_suppressed && notification_target_contact_id(&inner.persisted, popup).is_some_and(|id| {
            inner.persisted.contacts.iter().any(|contact| contact.id == id && contact.is_self)
        })
}

fn pending_popup_count(state: &PersistedState) -> usize {
    state.pending_popups.len() + state.deferred_overflow_pings.len() + state.deferred_once_reminders.len()
}

/// Enqueues a non-preview popup or promotes it directly to `active_popup` if unsuppressed & idle.
fn enqueue_popup(inner: &mut InnerState, mut popup: PopupPayload) -> Option<PopupPayload> {
    popup.auto_expand = inner.persisted.preferences.auto_expand_popup;
    let now_ms = Utc::now().timestamp_millis();
    if receipt_blocks(&inner.persisted, &popup, now_ms) { return None; }

    // Avoid duplicating an identical popup currently active or waiting in backlog
    if let Some(ref active) = inner.active_popup {
        if !active.is_preview && device_sync::popup_key(active) == device_sync::popup_key(&popup) {
            return None;
        }
    }
    if let Some(existing) = inner
        .persisted
        .pending_popups
        .iter_mut()
        .find(|p| device_sync::popup_key(p) == device_sync::popup_key(&popup))
    {
        if popup.is_daily_reminder {
            *existing = popup;
        }
        return None;
    }

    if can_present_popup(inner, &popup) && inner.active_popup.is_none() {
        popup.queued_remaining = pending_popup_count(&inner.persisted);
        apply_snooze_on_delivery(&mut inner.persisted, &mut popup, now_ms);
        inner.active_popup = Some(popup.clone());
        return Some(popup);
    }

    popup.queued_remaining = 0;
    inner.latest_pending_arrival = Some(device_sync::popup_key(&popup));
    inner.persisted.pending_popups.push(popup);
    limit_pending_popups(&mut inner.persisted, false);
    if let Some(ref mut active) = inner.active_popup {
        active.queued_remaining = pending_popup_count(&inner.persisted);
    }
    None
}

/// Pops the next valid queued popup when unsuppressed and no popup is currently displayed.
fn pop_next_pending_popup(inner: &mut InnerState, now_ms: i64) -> Option<PopupPayload> {
    reconcile_receipts(inner, now_ms);
    // Drop daily recurring reminders that went stale during extended DND/offline windows.
    inner.persisted.pending_popups.retain(|p| {
        if p.is_daily_reminder {
            now_ms.saturating_sub(p.created_at_ms) <= DAILY_REMINDER_BACKLOG_MAX_AGE_MS
        } else {
            true
        }
    });

    if inner.active_popup.is_some() {
        return None;
    }
    let index = inner.persisted.pending_popups.iter().position(|popup| can_present_popup(inner, popup));
    let mut next = index.map(|index| inner.persisted.pending_popups.remove(index))
        .or_else(|| {
            let (index, popup) = next_deferred_once(inner, now_ms)?;
            inner.persisted.deferred_once_reminders.remove(index);
            Some(popup)
        })
        .or_else(|| devices::next_overflow_ping(inner, now_ms))
        .or_else(|| updates::take_held_update_notice(inner))?;
    if next.source_kind == PopupSourceKind::InstantPing { inner.persisted.deferred_overflow_pings.remove(&next.id); }
    // Fill the newly freed position before another arrival can take it.
    // A sustained stream of pings must not starve a compacted one-time alarm.
    if inner.persisted.pending_popups.len() < MAX_PENDING_POPUPS {
        if let Some((index, waiting)) = next_deferred_once(inner, now_ms) {
            inner.persisted.deferred_once_reminders.remove(index);
            inner.persisted.pending_popups.push(waiting);
        }
    }
    next.auto_expand = inner.persisted.preferences.auto_expand_popup;
    next.queued_remaining = pending_popup_count(&inner.persisted);
    apply_snooze_on_delivery(&mut inner.persisted, &mut next, now_ms);
    inner.active_popup = Some(next.clone());
    Some(next)
}

fn default_preview_popup(persisted: &PersistedState, now_ms: i64) -> PopupPayload {
    PopupPayload {
        id: format!("preview-{}", uuid::Uuid::new_v4()),
                                occurrence_key: None,
        source_kind: PopupSourceKind::ScheduledReminder,
        header_label: "定时提醒".to_string(),
        message: "记得喝水！".to_string(),
        avatar_id: persisted.profile.avatar_id.clone(),
        custom_avatar_url: persisted.profile.custom_avatar_url.clone(),
        sender_name: persisted.profile.display_name.clone(),
        created_at_ms: now_ms,
        is_snooze_followup: false,
        origin_contact_id: Some("self".to_string()),
        auto_expand: persisted.preferences.auto_expand_popup,
        is_preview: true,
        is_default_preview: true,
        queued_remaining: 0,
        is_daily_reminder: false,
        relation: None,
        reply_to_message: None,
    }
}

fn push_history(history: &mut Vec<HistoryEntry>, entry: HistoryEntry) {
    history.insert(0, entry);
    if history.len() > MAX_HISTORY_ITEMS {
        history.truncate(MAX_HISTORY_ITEMS);
    }
}

fn trim_seen_ids(seen: &mut Vec<String>) {
    if seen.len() > MAX_SEEN_PING_IDS {
        let excess = seen.len() - MAX_SEEN_PING_IDS;
        seen.drain(0..excess);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::JsonFileStore;
    use crate::sync::NoopSyncTransport;

    #[test]
    fn service_creates_reminders_sends_pings_and_snoozes() {
        let dir = std::env::temp_dir().join(format!("dearping-svc-{}", uuid::Uuid::new_v4()));
        let store = Arc::new(JsonFileStore::new(dir.join("state.json")));
        let transport = Arc::new(NoopSyncTransport);
        let svc = DearPingService::new(store, transport).unwrap();

        let snap = svc
            .create_reminder(CreateReminderInput {
                title: "记得喝水!!!".to_string(),
                target_contact_id: "self".to_string(),
                schedule: ScheduleRule::Daily {
                    times: vec!["17:00".to_string(), "11:00".to_string(), "15:00".to_string()],
                },
            })
            .unwrap();
        assert_eq!(snap.reminders.len(), 1);
        assert_eq!(
            snap.reminders[0].reminder.schedule,
            ScheduleRule::Daily {
                times: vec!["11:00".to_string(), "15:00".to_string(), "17:00".to_string()]
            }
        );

        let snap2 = svc
            .send_instant_ping(SendInstantPingInput {
                content: "我想你啦!!".to_string(),
                target_contact_id: "self".to_string(),
                ..Default::default()
            })
            .unwrap();
        assert!(snap2.active_popup.is_some());
        assert_eq!(snap2.active_popup.as_ref().unwrap().message, "我想你啦!!");
        assert!(snap2.active_popup.as_ref().unwrap().auto_expand);

        let snap3 = svc.snooze_popup(Some(10)).unwrap();
        assert!(snap3.active_popup.is_none());
        assert!(snap3.instant_pings[0].snoozed_until_ms.is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn service_updates_existing_reminder() {
        let dir = std::env::temp_dir().join(format!("dearping-upd-{}", uuid::Uuid::new_v4()));
        let store = Arc::new(JsonFileStore::new(dir.join("state.json")));
        let transport = Arc::new(NoopSyncTransport);
        let svc = DearPingService::new(store, transport).unwrap();

        let snap = svc
            .create_reminder(CreateReminderInput {
                title: "喝水".to_string(),
                target_contact_id: "self".to_string(),
                schedule: ScheduleRule::Daily {
                    times: vec!["11:00".to_string()],
                },
            })
            .unwrap();
        let id = snap.reminders[0].reminder.id.clone();

        let updated = svc
            .update_reminder(UpdateReminderInput {
                id: id.clone(),
                title: "记得喝水!!!".to_string(),
                target_contact_id: "partner-default".to_string(),
                schedule: ScheduleRule::Daily {
                    times: vec!["16:00".to_string(), "09:30".to_string()],
                },
            })
            .unwrap();
        let rem = &updated.reminders[0].reminder;
        assert_eq!(updated.reminders.len(), 1);
        assert_eq!(rem.id, id);
        assert_eq!(rem.title, "记得喝水!!!");
        assert_eq!(rem.target_contact_id, "partner-default");
        assert_eq!(rem.direction, MessageDirection::Outgoing);
        assert_eq!(
            rem.schedule,
            ScheduleRule::Daily {
                times: vec!["09:30".to_string(), "16:00".to_string()]
            }
        );

        assert!(svc
            .update_reminder(UpdateReminderInput {
                id: "missing".to_string(),
                title: "x".to_string(),
                target_contact_id: "self".to_string(),
                schedule: ScheduleRule::Daily {
                    times: vec!["10:00".to_string()],
                },
            })
            .is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preferences_dnd_and_live_peer_profile_sync() {
        let dir = std::env::temp_dir().join(format!("dearping-prefs-{}", uuid::Uuid::new_v4()));
        let store = Arc::new(JsonFileStore::new(dir.join("state.json")));
        let transport = Arc::new(NoopSyncTransport);
        let svc = DearPingService::new(store, transport).unwrap();
        svc.upsert_contact(UpsertContactInput { id: Some("partner-default".into()), name: "Peer".into(), relation: RelationKind::Partner,
            avatar_id: "boy_beanie".into(), custom_avatar_url: None, pairing_secret: "test-profile-room".into() }).unwrap();

        // Check default preferences
        let initial = svc.get_snapshot();
        assert_eq!(initial.preferences.theme_mode, crate::domain::ThemeMode::System);
        assert!(!initial.preferences.dnd_enabled);
        assert!(initial.preferences.auto_expand_popup);
        assert!(initial.autostart_enabled);
        assert!(initial.preferences.hide_popup_when_screen_sharing);

        // Enable DND and verify incoming live ping is stored in history but does NOT pop up
        let mut prefs = initial.preferences.clone();
        prefs.dnd_enabled = true;
        prefs.auto_expand_popup = false;
        prefs.theme_mode = crate::domain::ThemeMode::Dark;
        let updated = svc.update_preferences(prefs).unwrap();
        assert!(updated.preferences.dnd_enabled);
        assert!(updated.contacts.iter().find(|c| c.is_self).unwrap().remote_dnd_enabled);

        svc.handle_sync_inbound(SyncInbound::LiveEvent {
            room_id: derive_room_keys("test-profile-room").unwrap().room_id,
            contact_id: "partner-default".to_string(),
            event: WireLiveEvent::InstantPing {
                sender_user_id: None,
                sender_device_id: "peer-dev".to_string(),
                sender_name: "老公".to_string(),
                sender_avatar_id: "shiba_cute".to_string(),
                sender_custom_avatar_url: None,
                sender_animated_avatar_url: None,
                ping: WireInstantPing {
                    id: "ping-dnd-1".to_string(),
                    content: "晚安".to_string(),
                    created_at_ms: Utc::now().timestamp_millis(),
                    reply_to_id: None,
                    reply_to_message: None,
                },
            },
        });
        let after_ping = svc.get_snapshot();
        assert!(after_ping.active_popup.is_none());
        assert_eq!(after_ping.instant_pings.len(), 1);
        // Incoming pings carry my remark for the contact, not the nickname the peer publishes.
        assert_eq!(after_ping.instant_pings[0].sender_name, "Peer");
        assert_eq!(after_ping.history[0].peer_name, "Peer");
        svc.upsert_contact(UpsertContactInput { id: Some("partner-default".into()), name: "宝宝".into(), relation: RelationKind::Partner,
            avatar_id: "boy_beanie".into(), custom_avatar_url: None, pairing_secret: "test-profile-room".into() }).unwrap();
        assert_eq!(svc.get_snapshot().instant_pings[0].sender_name, "宝宝");

        // Live ProfileUpdated updates partner avatar & remote DND flag
        svc.handle_sync_inbound(SyncInbound::LiveEvent {
            room_id: derive_room_keys("test-profile-room").unwrap().room_id,
            contact_id: "partner-default".to_string(),
            event: WireLiveEvent::ProfileUpdated {
                sender_user_id: None,
                sender_device_id: "peer-dev".to_string(),
                sender_name: "老公".to_string(),
                sender_avatar_id: "cat_peach".to_string(),
                sender_custom_avatar_url: Some("data:image/png;base64,YQ==".to_string()),
                sender_animated_avatar_url: None,
                sender_dnd_enabled: true,
                updated_at_ms: Utc::now().timestamp_millis(),
            },
        });
        let after_profile = svc.get_snapshot();
        let partner = after_profile
            .contacts
            .iter()
            .find(|c| c.id == "partner-default")
            .unwrap();
        assert_eq!(partner.avatar_id, "cat_peach");
        assert_eq!(
            partner.custom_avatar_url.as_deref(),
            Some("data:image/png;base64,YQ==")
        );
        assert!(partner.remote_dnd_enabled);
        assert!(partner.avatar_synced);

        // Manual preview still triggers even when DND is ON, with is_preview=true and auto_expand=false
        let preview = svc.trigger_preview_popup(None);
        assert!(preview.is_preview);
        assert!(!preview.auto_expand);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gif_avatars_reach_new_peers_without_breaking_old_ones() {
        let dir = std::env::temp_dir().join(format!("dearping-gif-{}", uuid::Uuid::new_v4()));
        let svc = DearPingService::new(Arc::new(JsonFileStore::new(dir.join("state.json"))), Arc::new(NoopSyncTransport)).unwrap();
        svc.upsert_contact(UpsertContactInput { id: Some("partner-default".into()), name: "Peer".into(), relation: RelationKind::Partner,
            avatar_id: "boy_beanie".into(), custom_avatar_url: None, pairing_secret: "test-gif-room".into() }).unwrap();
        let gif = "data:image/gif;base64,R0lGODlhAQABAAAAACw=".to_string();
        svc.update_profile(UpdateProfileInput { display_name: "我".into(), avatar_id: "custom".into(), custom_avatar_url: Some(gif.clone()) }).unwrap();

        // Outgoing: the legacy field stays empty, which peers without GIF support accept.
        let (_, wire) = build_room_state_for_contact(&svc.inner.lock().unwrap().persisted, "partner-default").unwrap();
        let json = serde_json::to_value(&wire).unwrap();
        assert!(json["sender_custom_avatar_url"].is_null());
        assert_eq!(json["sender_animated_avatar_url"], gif.as_str());
        let profile = serde_json::to_value(build_profile_live_event(&svc.inner.lock().unwrap().persisted, 0)).unwrap();
        assert!(profile["sender_custom_avatar_url"].is_null());
        assert_eq!(profile["sender_animated_avatar_url"], gif.as_str());

        // Incoming: the animated field becomes the contact's avatar.
        svc.handle_sync_inbound(SyncInbound::LiveEvent {
            room_id: derive_room_keys("test-gif-room").unwrap().room_id,
            contact_id: "partner-default".to_string(),
            event: WireLiveEvent::ProfileUpdated {
                sender_user_id: None, sender_device_id: "peer-dev".into(), sender_name: "Peer".into(),
                sender_avatar_id: "custom".into(), sender_custom_avatar_url: None, sender_animated_avatar_url: Some(gif.clone()),
                sender_dnd_enabled: false, updated_at_ms: Utc::now().timestamp_millis(),
            },
        });
        let partner = svc.get_snapshot().contacts.into_iter().find(|c| c.id == "partner-default").unwrap();
        assert_eq!(partner.custom_avatar_url, Some(gif));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dnd_and_offline_backlog_flushes_sequentially_on_resume() {
        let dir = std::env::temp_dir().join(format!("dearping-q-{}", uuid::Uuid::new_v4()));
        let store = Arc::new(JsonFileStore::new(dir.join("state.json")));
        let transport = Arc::new(NoopSyncTransport);
        let svc = DearPingService::new(store, transport).unwrap();
        svc.upsert_contact(UpsertContactInput { id: Some("partner-default".into()), name: "Peer".into(), relation: RelationKind::Partner,
            avatar_id: "boy_beanie".into(), custom_avatar_url: None, pairing_secret: "test-offline-room".into() }).unwrap();

        let mut prefs = svc.get_snapshot().preferences;
        prefs.dnd_enabled = true;
        svc.update_preferences(prefs.clone()).unwrap();

        let now = Utc::now().timestamp_millis();
        let three_days_ago = now - 3 * 24 * 60 * 60 * 1000;

        // Offline snapshot containing 2 missed messages from 3 days ago arrives while DND is ON
        svc.handle_sync_inbound(SyncInbound::StateSnapshot {
            room_id: derive_room_keys("test-offline-room").unwrap().room_id,
            contact_id: "partner-default".to_string(),
            snapshot: WireStateSnapshot {
                sender_user_id: None,
                contact_approval: None,
                notification_receipts: Vec::new(),
                reminder_versions: Default::default(),
                deleted_reminders: Default::default(),
                sender_device_id: "peer-dev".to_string(),
                sender_name: "老公".to_string(),
                sender_avatar_id: "boy_beanie".to_string(),
                sender_custom_avatar_url: None,
                sender_animated_avatar_url: None,
                sender_dnd_enabled: false,
                reminders: Vec::new(),
                recent_pings: vec![
                    WireInstantPing {
                        id: "offline-2".to_string(),
                        content: "第二条离线消息".to_string(),
                        created_at_ms: three_days_ago + 60_000,
                        reply_to_id: None,
                        reply_to_message: None,
                    },
                    WireInstantPing {
                        id: "offline-1".to_string(),
                        content: "第一条离线消息".to_string(),
                        created_at_ms: three_days_ago,
                        reply_to_id: None,
                        reply_to_message: None,
                    },
                ],
                updated_at_ms: now,
                backlog_pages: vec![],
                backlog_only: false,
            },
        });
        assert!(svc.get_active_popup().is_none());

        // Turn DND OFF -> oldest missed message pops first with queued_remaining == 1
        prefs.dnd_enabled = false;
        svc.update_preferences(prefs).unwrap();
        let first = svc.get_active_popup().expect("first queued popup should show");
        assert_eq!(first.id, "offline-1");
        assert_eq!(first.created_at_ms, three_days_ago);
        assert_eq!(first.queued_remaining, 1);
        assert_eq!(first.sender_name, "Peer");
        assert_eq!(first.header_label, "来自 Peer");

        // Acknowledge first -> second pops immediately with queued_remaining == 0
        svc.acknowledge_popup().unwrap();
        let second = svc.get_active_popup().expect("second queued popup should show");
        assert_eq!(second.id, "offline-2");
        assert_eq!(second.queued_remaining, 0);

        // Acknowledge second -> queue empty
        svc.acknowledge_popup().unwrap();
        assert!(svc.get_active_popup().is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reply_popup_acknowledges_original_and_delivers_reply_header_for_self_and_peer() {
        let dir = std::env::temp_dir().join(format!("dearping-reply-{}", uuid::Uuid::new_v4()));
        let store_a = Arc::new(JsonFileStore::new(dir.join("a.json")));
        let store_b = Arc::new(JsonFileStore::new(dir.join("b.json")));
        let svc_a = DearPingService::new(store_a, Arc::new(NoopSyncTransport)).unwrap();
        let svc_b = DearPingService::new(store_b, Arc::new(NoopSyncTransport)).unwrap();
        svc_a
            .upsert_contact(UpsertContactInput {
                id: Some("partner-default".into()),
                name: "宝宝".into(),
                relation: RelationKind::Partner,
                avatar_id: "boy_beanie".into(),
                custom_avatar_url: None,
                pairing_secret: "reply-test-room".into(),
            })
            .unwrap();
        svc_b
            .upsert_contact(UpsertContactInput {
                id: Some("partner-default".into()),
                name: "老公".into(),
                relation: RelationKind::Partner,
                avatar_id: "girl_warm".into(),
                custom_avatar_url: None,
                pairing_secret: "reply-test-room".into(),
            })
            .unwrap();

        // 1. Self reply: acknowledges old message, records history, and immediately shows new popup with "回复 <orig>".
        svc_a
            .send_instant_ping(SendInstantPingInput {
                content: "记得喝水！".into(),
                target_contact_id: "self".into(),
                ..Default::default()
            })
            .unwrap();
        let orig = svc_a.get_active_popup().unwrap();
        let after_self_reply = svc_a
            .reply_popup_for(
                "好哒马上喝~".into(),
                Some(crate::domain::NotificationRef {
                    id: orig.id.clone(),
                    occurrence_key: orig.occurrence_key.clone(),
                }),
            )
            .unwrap();
        let self_reply_popup = after_self_reply.active_popup.expect("self reply popup should show");
        assert_eq!(self_reply_popup.message, "好哒马上喝~");
        assert_eq!(self_reply_popup.reply_to_message.as_deref(), Some("记得喝水！"));
        assert_eq!(self_reply_popup.header_label, "回复 记得喝水！");
        assert!(after_self_reply
            .instant_pings
            .iter()
            .find(|p| p.id == orig.id)
            .unwrap()
            .acknowledged_at_ms
            .is_some());
        assert!(after_self_reply.history.iter().any(|h| h.detail == "已回复" && h.ref_id == orig.id));
        assert!(after_self_reply
            .history
            .iter()
            .any(|h| h.detail == format!("回复 {}", after_self_reply.profile.display_name) && h.title == "好哒马上喝~"));
        svc_a.acknowledge_popup().unwrap();

        // 2. Remote peer receives message -> replies -> sender receives "回复 <orig>" popup & retained snapshot keeps reply metadata.
        let room_id = derive_room_keys("reply-test-room").unwrap().room_id;
        svc_b.handle_sync_inbound(SyncInbound::LiveEvent {
            room_id: room_id.clone(),
            contact_id: "partner-default".into(),
            event: WireLiveEvent::InstantPing {
                sender_user_id: None,
                sender_device_id: "dev-a".into(),
                sender_name: "A".into(),
                sender_avatar_id: "girl_warm".into(),
                sender_custom_avatar_url: None,
                sender_animated_avatar_url: None,
                ping: WireInstantPing {
                    id: "peer-msg-1".into(),
                    content: "晚上想吃什么？\n火锅还是烤肉".into(),
                    created_at_ms: Utc::now().timestamp_millis(),
                    reply_to_id: None,
                    reply_to_message: None,
                },
            },
        });
        assert_eq!(svc_b.get_active_popup().unwrap().id, "peer-msg-1");
        let after_b_reply = svc_b.reply_popup("吃火锅！".into()).unwrap();
        assert!(after_b_reply.active_popup.is_none());
        let sent_reply = after_b_reply
            .instant_pings
            .iter()
            .find(|p| p.content == "吃火锅！")
            .unwrap();
        assert_eq!(sent_reply.reply_to_id.as_deref(), Some("peer-msg-1"));
        assert_eq!(sent_reply.reply_to_message.as_deref(), Some("晚上想吃什么？ 火锅还是烤肉"));

        let (_, snapshot) = build_room_state_for_contact(&svc_b.inner.lock().unwrap().persisted, "partner-default").unwrap();
        assert_eq!(snapshot.recent_pings[0].reply_to_id.as_deref(), Some("peer-msg-1"));
        assert_eq!(snapshot.recent_pings[0].reply_to_message.as_deref(), Some("晚上想吃什么？ 火锅还是烤肉"));

        // Deliver snapshot to A (tests offline snapshot path + relabel preservation + snooze preservation).
        svc_a.handle_sync_inbound(SyncInbound::StateSnapshot {
            room_id,
            contact_id: "partner-default".into(),
            snapshot,
        });
        let a_popup = svc_a.get_active_popup().expect("A should receive reply popup");
        assert_eq!(a_popup.message, "吃火锅！");
        assert_eq!(a_popup.reply_to_message.as_deref(), Some("晚上想吃什么？ 火锅还是烤肉"));
        assert_eq!(a_popup.header_label, "回复 晚上想吃什么？ 火锅还是烤肉");

        // Renaming contact must not overwrite "回复 <orig>" header on queued popups.
        svc_a.snooze_popup(Some(5)).unwrap();
        {
            let mut inner = svc_a.inner.lock().unwrap();
            let now = Utc::now().timestamp_millis();
            inner.persisted.instant_pings[0].snoozed_until_ms = Some(now - 1);
            if let Some(r) = inner.persisted.notification_receipts.iter_mut().find(|r| r.ref_id == a_popup.id) {
                r.snoozed_until_ms = Some(now - 1);
            }
        }
        svc_a.tick_scheduler();
        let snoozed_popup = svc_a.get_active_popup().expect("snoozed reply popup should re-fire");
        assert_eq!(snoozed_popup.header_label, "回复 晚上想吃什么？ 火锅还是烤肉 · 稍后提醒");
        assert_eq!(snoozed_popup.reply_to_message.as_deref(), Some("晚上想吃什么？ 火锅还是烤肉"));

        // 3. Preview popup reply stays ephemeral without mutating durable history or pings.
        let before_pings = svc_a.get_snapshot().instant_pings.len();
        let before_history = svc_a.get_snapshot().history.len();
        svc_a.trigger_preview_popup(None);
        let preview_after = svc_a.reply_popup("预览回复测试".into()).unwrap();
        let preview_reply = preview_after.active_popup.unwrap();
        assert!(preview_reply.is_preview);
        assert_eq!(preview_reply.header_label, "回复 记得喝水！");
        assert_eq!(preview_reply.reply_to_message.as_deref(), Some("记得喝水！"));
        assert_eq!(preview_after.instant_pings.len(), before_pings);
        assert_eq!(preview_after.history.len(), before_history);

        // 4. Backward compatibility: legacy JSON without reply_to_* fields deserializes cleanly.
        let legacy_wire: WireInstantPing = serde_json::from_str(
            r#"{"id":"legacy-1","content":"旧版本消息","created_at_ms":1000}"#,
        )
        .unwrap();
        assert!(legacy_wire.reply_to_id.is_none());
        assert!(legacy_wire.reply_to_message.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reply_popup_validates_inputs_and_rolls_back_on_storage_failure() {
        use std::sync::atomic::{AtomicBool, Ordering};
        struct FailingStore {
            saved: Mutex<PersistedState>,
            fail: AtomicBool,
        }
        impl StateStore for FailingStore {
            fn load(&self) -> Result<PersistedState, crate::storage::StorageError> {
                Ok(self.saved.lock().unwrap().clone())
            }
            fn save(&self, state: &PersistedState) -> Result<(), crate::storage::StorageError> {
                if self.fail.load(Ordering::SeqCst) {
                    return Err(crate::storage::StorageError::Io(std::io::Error::other("disk full")));
                }
                *self.saved.lock().unwrap() = state.clone();
                Ok(())
            }
        }
        let store = Arc::new(FailingStore {
            saved: Mutex::new(PersistedState::new_default()),
            fail: AtomicBool::new(false),
        });
        let svc = DearPingService::new(store.clone(), Arc::new(NoopSyncTransport)).unwrap();
        assert_eq!(svc.reply_popup("   ".into()).unwrap_err(), "请输入想说的话");
        assert_eq!(svc.reply_popup("hi".into()).unwrap_err(), "当前没有可回复的提醒");

        svc.send_instant_ping(SendInstantPingInput {
            content: "原始消息".into(),
            target_contact_id: "self".into(),
            ..Default::default()
        })
        .unwrap();
        let active = svc.get_active_popup().unwrap();
        assert_eq!(
            svc.reply_popup_for(
                "hi".into(),
                Some(crate::domain::NotificationRef {
                    id: "wrong-id".into(),
                    occurrence_key: None,
                }),
            )
            .unwrap_err(),
            "该提醒已关闭或已切换"
        );

        let before = serde_json::to_value(svc.get_snapshot()).unwrap();
        store.fail.store(true, Ordering::SeqCst);
        assert!(svc.reply_popup("不会写入".into()).is_err());
        assert_eq!(serde_json::to_value(svc.get_snapshot()).unwrap(), before);
        assert_eq!(svc.get_active_popup().unwrap().id, active.id);
    }
}
