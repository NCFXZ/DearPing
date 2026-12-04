mod contact_requests;
mod devices;
mod pairing;
#[cfg(test)]
mod devices_tests;
#[cfg(test)]
mod contact_requests_tests;
#[cfg(test)]
mod adversarial_tests;
#[cfg(test)]
mod runtime_tests;
use crate::device_sync::{self, ReceiptStatus};
use devices::{put_receipt, receipt_blocks, reconcile_receipts, remember_snooze_delivery, recover_unread_pings};
use crate::crypto::{derive_room_keys, generate_pairing_code};
use crate::domain::{
    AppPreferences, AppStateSnapshot, Contact, CreateReminderInput, HistoryEntry, HistoryKind,
    HistoryStatus, InstantPing, MessageDirection, PersistedState, PopupPayload, PopupSourceKind,
    PreferencesPatch, RelationKind, Reminder, ReminderView, ScheduleRule, SendInstantPingInput, SyncSettings,
    SyncStatusInfo, UpdateProfileInput, UpdateReminderInput, UpdateStatusInfo, UpsertContactInput,
    UNKNOWN_PEER_NAME,
};
use crate::scheduler::{
    check_reminder_due, format_trigger_label, local_timezone_label, next_trigger_local,
    normalize_schedule_rule, DueTrigger, SNOOZE_DURATION_MS,
};
use crate::storage::StateStore;
use crate::sync::{
    RoomSubscription, SyncInbound, SyncTransport, WireInstantPing, WireLiveEvent, WireReminder,
    WireStateSnapshot,
};
use chrono::{Local, TimeZone, Utc};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

const MAX_HISTORY_ITEMS: usize = 300;
const MAX_SEEN_PING_IDS: usize = 500;
const MAX_PENDING_POPUPS: usize = 50;
const MAX_SNAPSHOT_UNACKED_PINGS: usize = 30;
// A peer with a badly skewed clock must not freeze nickname changes until that future date.
const MAX_NICKNAME_CLOCK_SKEW_MS: i64 = 5 * 60 * 1000;
const DAILY_REMINDER_BACKLOG_MAX_AGE_MS: i64 = 2 * 60 * 60 * 1000;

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
    device_data_received: HashSet<String>,
    device_pending_snapshots: std::collections::BTreeMap<String, device_sync::DeviceWireSnapshot>,
    contact_waiting: HashSet<String>,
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
                device_data_received: HashSet::new(),
                device_pending_snapshots: Default::default(),
                contact_waiting: HashSet::new(),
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
                if !active.is_preview {
                    active.queued_remaining = 0;
                    let dup = guard.persisted.pending_popups.iter().any(|p| {
                        device_sync::popup_key(p) == device_sync::popup_key(&active)
                    });
                    if !dup {
                        guard.persisted.pending_popups.insert(0, active);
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
            if active.is_preview || active.id != expected.id || active.occurrence_key != expected.occurrence_key || is_suppressed(&inner) {
                return Ok(false);
            }
            let active_key = device_sync::popup_key(active);
            let Some(key) = inner.latest_pending_arrival.clone() else { return Ok(false); };
            let candidate = inner.persisted.pending_popups.iter().position(|p| device_sync::popup_key(p) == key);
            let Some(index) = candidate else { inner.latest_pending_arrival = None; return Ok(false); };
            let pending = &inner.persisted.pending_popups[index];
            if key == active_key || pending.is_preview || receipt_blocks(&inner.persisted, pending, now_ms) ||
                (pending.is_daily_reminder && now_ms.saturating_sub(pending.created_at_ms) > DAILY_REMINDER_BACKLOG_MAX_AGE_MS) {
                inner.latest_pending_arrival = None;
                return Ok(false);
            }
            let checkpoint = inner.clone();
            let mut next = inner.persisted.pending_popups.remove(index);
            let mut previous = inner.active_popup.take().unwrap();
            previous.queued_remaining = 0;
            if !inner.persisted.pending_popups.iter().any(|p| device_sync::popup_key(p) == active_key) {
                inner.persisted.pending_popups.push(previous);
            }
            next.auto_expand = inner.persisted.preferences.auto_expand_popup;
            next.queued_remaining = inner.persisted.pending_popups.len();
            remember_snooze_delivery(&mut inner.persisted, &next);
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
        let title = input.title.trim().to_string();
        if title.is_empty() {
            return Err("请输入提醒内容".to_string());
        }
        let schedule = normalize_schedule_rule(input.schedule)?;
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
        let (snapshot, maybe_room_sync) = {
            let mut guard = self.inner.lock().unwrap();
            let checkpoint=guard.clone();
            let target_contact_id = {
                let rem = guard
                    .persisted
                    .reminders
                    .iter_mut()
                    .find(|r| r.id == reminder_id)
                    .ok_or_else(|| "未找到该提醒".to_string())?;
                rem.enabled = enabled;
                rem.updated_at_ms = now_ms;
                if !enabled {
                    rem.snoozed_until_ms = None;
                }
                if rem.direction == MessageDirection::Outgoing {
                    Some(rem.target_contact_id.clone())
                } else {
                    None
                }
            };
            self.save_transaction(&mut guard,checkpoint)?;
            let room_sync = target_contact_id
                .as_deref()
                .and_then(|cid| build_room_state_for_contact(&guard.persisted, cid));
            (build_snapshot(&guard), room_sync)
        };

        if let Some((room, wire_state)) = maybe_room_sync {
            self.transport.publish_state(room, wire_state);
        }
        self.emit_state_changed(snapshot.clone());
        Ok(snapshot)
    }

    /// 编辑自己创建的提醒（来自对方的提醒只读）。对象变更时，新旧两个配对房间都会重新发布状态。
    pub fn update_reminder(&self, input: UpdateReminderInput) -> Result<AppStateSnapshot, String> {
        let title = input.title.trim().to_string();
        if title.is_empty() {
            return Err("请输入提醒内容".to_string());
        }
        let schedule = normalize_schedule_rule(input.schedule)?;
        let now_ms = Utc::now().timestamp_millis();

        let (snapshot, room_syncs) = {
            let mut guard = self.inner.lock().unwrap();
            let checkpoint=guard.clone();
            let contact = guard
                .persisted
                .contacts
                .iter()
                .find(|c| c.id == input.target_contact_id)
                .cloned()
                .ok_or_else(|| "未找到对应的提醒对象".to_string())?;

            let previous_target = {
                let rem = guard
                    .persisted
                    .reminders
                    .iter_mut()
                    .find(|r| r.id == input.id)
                    .ok_or_else(|| "未找到该提醒".to_string())?;
                if rem.direction == MessageDirection::Incoming {
                    return Err("对方设置的提醒不能修改".to_string());
                }
                let previous = if rem.direction == MessageDirection::Outgoing {
                    Some(rem.target_contact_id.clone())
                } else {
                    None
                };
                rem.title = title;
                rem.schedule = schedule;
                rem.target_contact_id = contact.id.clone();
                rem.target_name = contact.name.clone();
                rem.direction = if contact.is_self {
                    MessageDirection::SelfOnly
                } else {
                    MessageDirection::Outgoing
                };
                rem.updated_at_ms = now_ms;
                rem.last_fired_slot = None;
                rem.snoozed_until_ms = None;
                previous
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
            (build_snapshot(&guard), syncs)
        };

        for (room, wire_state) in room_syncs {
            self.transport.publish_state(room, wire_state);
        }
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
        let content = input.content.trim().to_string();
        if content.is_empty() {
            return Err("请输入想说的话".to_string());
        }
        let now_ms = Utc::now().timestamp_millis();

        let (snapshot, local_popup, maybe_live, maybe_state) = {
            let mut guard = self.inner.lock().unwrap();
            let checkpoint=guard.clone();
            let contact = guard
                .persisted
                .contacts
                .iter()
                .find(|c| c.id == input.target_contact_id)
                .cloned()
                .ok_or_else(|| "未找到对应的提醒对象".to_string())?;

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
                    detail: format!("立即发送给 {}", contact.name),
                },
            );

            let local_popup = if contact.is_self {
                let payload = PopupPayload {
                    id: ping.id.clone(),
                                occurrence_key: None,
                    source_kind: PopupSourceKind::InstantPing,
                    header_label: format!("来自 {}", guard.persisted.profile.display_name),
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
                };
                enqueue_popup(&mut guard, payload)
            } else {
                None
            };

            let maybe_live = if !contact.is_self {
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
                            id: ping.id.clone(),
                            content: ping.content.clone(),
                            created_at_ms: ping.created_at_ms,
                        },
                    };
                    (room, event)
                })
            } else {
                None
            };

            guard.persisted.instant_pings.insert(0, ping);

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

    pub fn patch_preferences(&self, patch: PreferencesPatch) -> Result<AppStateSnapshot, String> {
        let now_ms = Utc::now().timestamp_millis();
        let (snapshot, rooms_to_publish, live_broadcast, flushed_popup) = {
            let mut guard = self.inner.lock().unwrap();
            let checkpoint = (guard.persisted.clone(), guard.active_popup.clone());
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

            if let Err(error) = self.save_inner(&mut guard) {
                guard.persisted = checkpoint.0;
                guard.active_popup = checkpoint.1;
                return Err(error.to_string());
            }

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
                        id: rem.id.clone(),
                                occurrence_key: rem.last_fired_slot.clone(),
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
        let (snapshot, maybe_ack, next_popup) = {
            let mut guard = self.inner.lock().unwrap();
            if expected.as_ref().map_or(false, |e| !guard.active_popup.as_ref().map_or(false, |p| p.id == e.id && p.occurrence_key == e.occurrence_key)) {
                return Ok(build_snapshot(&guard));
            }
            let checkpoint = (guard.persisted.clone(), guard.active_popup.clone());
            let active = guard.active_popup.take();
            let mut ack_event = None;

            // Friend-request notices just close: no receipt, history row or peer acknowledgement.
            if let Some(popup) = active.filter(|p| !p.source_kind.is_contact_notice()) {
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
                    PopupSourceKind::ContactRequest | PopupSourceKind::ContactAccepted => {}
                }

                push_history(
                    &mut guard.persisted.history,
                    HistoryEntry {
                        id: uuid::Uuid::new_v4().to_string(),
                        ref_id: popup.id.clone(),
                        title: popup.message.clone(),
                        peer_name: popup.sender_name.clone(),
                        direction: MessageDirection::Incoming,
                        kind: match popup.source_kind {
                            PopupSourceKind::ScheduledReminder => HistoryKind::Daily,
                            _ => HistoryKind::Instant,
                        },
                        status: HistoryStatus::Acknowledged,
                        timestamp_ms: now_ms,
                        detail: "已点击「知道啦」".to_string(),
                    },
                );

                if let Some(cid) = popup.origin_contact_id.as_deref() {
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
            if let Err(error) = self.save_inner(&mut guard) {
                guard.persisted = checkpoint.0; guard.active_popup = checkpoint.1;
                return Err(error.to_string());
            }
            (build_snapshot(&guard), ack_event, next_popup)
        };

        if let Some((room, evt)) = maybe_ack {
            self.transport.publish_live(room, evt);
        }
        self.publish_all_room_states();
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

        let (snapshot, maybe_snooze_evt, next_popup) = {
            let mut guard = self.inner.lock().unwrap();
            if expected.as_ref().map_or(false, |e| !guard.active_popup.as_ref().map_or(false, |p| p.id == e.id && p.occurrence_key == e.occurrence_key)) {
                return Ok(build_snapshot(&guard));
            }
            let checkpoint = (guard.persisted.clone(), guard.active_popup.clone());
            let active = guard.active_popup.take();
            let mut snooze_evt = None;

            // A friend-request notice is not snoozed: it closes and the request stays in the list.
            if let Some(popup) = active.filter(|p| !p.source_kind.is_contact_notice()) {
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
                    PopupSourceKind::ContactRequest | PopupSourceKind::ContactAccepted => {}
                }

                push_history(
                    &mut guard.persisted.history,
                    HistoryEntry {
                        id: uuid::Uuid::new_v4().to_string(),
                        ref_id: popup.id.clone(),
                        title: popup.message.clone(),
                        peer_name: popup.sender_name.clone(),
                        direction: MessageDirection::Incoming,
                        kind: match popup.source_kind {
                            PopupSourceKind::ScheduledReminder => HistoryKind::Daily,
                            _ => HistoryKind::Instant,
                        },
                        status: HistoryStatus::Snoozed,
                        timestamp_ms: now_ms,
                        detail: format!("稍后 {} 分钟再提醒", delay_ms / 60_000),
                    },
                );

                if let Some(cid) = popup.origin_contact_id.as_deref() {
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
            if let Err(error) = self.save_inner(&mut guard) {
                guard.persisted = checkpoint.0; guard.active_popup = checkpoint.1;
                return Err(error.to_string());
            }
            (build_snapshot(&guard), snooze_evt, next_popup)
        };

        if let Some((room, evt)) = maybe_snooze_evt {
            self.transport.publish_live(room, evt);
        }
        self.publish_all_room_states();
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
        if self.inner.lock().unwrap().persisted.device_sync.removed { return; }
        let now_local = Local::now().naive_local();
        let now_ms = Utc::now().timestamp_millis();

        let (triggered_popup, maybe_snapshot) = {
            let mut guard = self.inner.lock().unwrap();
            if guard.persisted.device_sync.removed { return; }
            let checkpoint = guard.clone();
            let mut fired_list: Vec<PopupPayload> = Vec::new();
            let mut dirty = false;

            let auto_expand = guard.persisted.preferences.auto_expand_popup;
            let suppressed = is_suppressed(&guard);

            reconcile_receipts(&mut guard, now_ms);
            // 1. Check all due reminders (including any missed Once reminders after shutdown)
            for rem in &mut guard.persisted.reminders {
                if let Some(trigger) = check_reminder_due(rem, now_local, now_ms) {
                    match trigger {
                        DueTrigger::ScheduledSlot {
                            slot_key,
                            scheduled_at_ms,
                            is_daily,
                        } => {
                            rem.last_fired_slot = Some(slot_key.clone());
                            rem.snoozed_until_ms = None;
                            if matches!(rem.schedule, ScheduleRule::Once { .. }) {
                                rem.enabled = false;
                            }
                            fired_list.push(PopupPayload {
                                id: rem.id.clone(),
                                occurrence_key: rem.last_fired_slot.clone(),
                                source_kind: PopupSourceKind::ScheduledReminder,
                                header_label: "定时提醒".to_string(),
                                message: rem.title.clone(),
                                avatar_id: rem.sender_avatar_id.clone(),
                                custom_avatar_url: rem.sender_custom_avatar_url.clone(),
                                sender_name: rem.sender_name.clone(),
                                created_at_ms: scheduled_at_ms,
                                is_snooze_followup: false,
                                origin_contact_id: Some(rem.target_contact_id.clone()),
                                auto_expand,
                                is_preview: false,
                                is_default_preview: false,
                                queued_remaining: 0,
                                is_daily_reminder: is_daily,
                                relation: None,
                            });
                        }
                        DueTrigger::SnoozeFollowup => {
                            rem.snoozed_until_ms = None;
                            fired_list.push(PopupPayload {
                                id: rem.id.clone(),
                                occurrence_key: rem.last_fired_slot.clone(),
                                source_kind: PopupSourceKind::ScheduledReminder,
                                header_label: "定时提醒 · 稍后提醒".to_string(),
                                message: rem.title.clone(),
                                avatar_id: rem.sender_avatar_id.clone(),
                                custom_avatar_url: rem.sender_custom_avatar_url.clone(),
                                sender_name: rem.sender_name.clone(),
                                created_at_ms: now_ms,
                                is_snooze_followup: true,
                                origin_contact_id: Some(rem.target_contact_id.clone()),
                                auto_expand,
                                is_preview: false,
                                is_default_preview: false,
                                queued_remaining: 0,
                                is_daily_reminder: matches!(rem.schedule, ScheduleRule::Daily { .. }),
                                relation: None,
                            });
                        }
                    }
                    dirty = true;
                }
            }

            // 2. Check snoozed instant pings
            for ping in &mut guard.persisted.instant_pings {
                if let Some(snooze_ms) = ping.snoozed_until_ms {
                    if now_ms >= snooze_ms {
                        ping.snoozed_until_ms = None;
                        fired_list.push(PopupPayload {
                            id: ping.id.clone(),
                                occurrence_key: None,
                            source_kind: PopupSourceKind::InstantPing,
                            header_label: format!("来自 {} · 稍后提醒", ping.sender_name),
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
                push_history(
                    &mut guard.persisted.history,
                    HistoryEntry {
                        id: uuid::Uuid::new_v4().to_string(),
                        ref_id: popup.id.clone(),
                        title: popup.message.clone(),
                        peer_name: popup.sender_name.clone(),
                        direction: MessageDirection::Incoming,
                        kind: match popup.source_kind {
                            PopupSourceKind::ScheduledReminder => {
                                if popup.is_daily_reminder {
                                    HistoryKind::Daily
                                } else {
                                    HistoryKind::Once
                                }
                            }
                            _ => HistoryKind::Instant,
                        },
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
                    let accepted = contact_requests::mark_request_accepted(&mut guard, &contact_id, &wire.sender_name,
                        &wire.sender_avatar_id, &wire.sender_custom_avatar_url, wire.contact_approval.as_ref(), now_ms);

                    let contact_name = contact_label(&guard.persisted, &contact_id, &wire.sender_name);

                    // Record-level versions prevent one computer's older snapshot from erasing
                    // reminders written on another computer. Legacy snapshots are scoped to their sender.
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
                        let old = guard.persisted.reminders.iter().find(|r| r.id == wrem.id && r.target_contact_id == contact_id);
                        let last_fired_slot = old.and_then(|r| r.last_fired_slot.clone());
                        let snoozed_until_ms = old.and_then(|r| r.snoozed_until_ms);
                        guard.persisted.reminders.retain(|r| !(r.id == wrem.id && r.target_contact_id == contact_id && r.direction == MessageDirection::Incoming));
                        guard.persisted.reminders.push(Reminder {
                            id: wrem.id, title: wrem.title, sender_device_id: wire.sender_device_id.clone(),
                            sender_name: contact_name.clone(), sender_avatar_id: wire.sender_avatar_id.clone(),
                            sender_custom_avatar_url: wire.sender_custom_avatar_url.clone(), target_contact_id: contact_id.clone(),
                            target_name: contact_name.clone(), direction: MessageDirection::Incoming, schedule: wrem.schedule,
                            enabled: wrem.enabled, created_at_ms: wrem.created_at_ms, updated_at_ms: wrem.updated_at_ms,
                            last_fired_slot, snoozed_until_ms,
                        });
                        guard.persisted.peer_reminder_versions.insert(key, version);
                    }
                    for receipt in wire.notification_receipts {
                        if peer_receipt_allowed(&guard.persisted, &contact_id, &receipt.ref_id, &receipt.source_kind) {
                            devices::merge_peer_receipt(&mut guard.persisted, receipt);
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
                        .filter(|p| seen.insert(p.id.clone()))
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
                                detail: if suppressed {
                                    format!("已暂存待补发 · 来自 {contact_name}")
                                } else {
                                    format!("收到来自 {contact_name} 的即时消息")
                                },
                            },
                        );

                        let payload = PopupPayload {
                            id: wping.id,
                                occurrence_key: None,
                            source_kind: PopupSourceKind::InstantPing,
                            header_label: format!("来自 {contact_name}"),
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
                    let remaining_len = guard.persisted.pending_popups.len();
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
                                        detail: if suppressed {
                                            format!("已暂存待补发 · 来自 {sender_name}")
                                        } else {
                                            format!("来自 {sender_name}")
                                        },
                                    },
                                );

                                let payload = PopupPayload {
                                    id: ping.id,
                                occurrence_key: None,
                                    source_kind: PopupSourceKind::InstantPing,
                                    header_label: format!("来自 {sender_name}"),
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
                                };
                                popup = enqueue_popup(&mut guard, payload);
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
                            if !peer_receipt_allowed(&guard.persisted, &contact_id, &ref_id, &source_kind.clone().unwrap_or(PopupSourceKind::InstantPing)) { return; }
                            let responder_name = contact_label(&guard.persisted, &contact_id, &responder_name);
                            let changed = devices::merge_peer_receipt(&mut guard.persisted, device_sync::NotificationReceipt {
                                ref_id: ref_id.clone(), source_kind: source_kind.unwrap_or(PopupSourceKind::InstantPing), occurrence_key,
                                status: ReceiptStatus::Acknowledged, timestamp_ms, snoozed_until_ms: None,
                            });
                            if !changed { return; }
                            reconcile_receipts(&mut guard, now_ms);
                            let mut acked_outgoing = false;
                            if let Some(p) = guard
                                .persisted
                                .instant_pings
                                .iter_mut()
                                .find(|p| p.id == ref_id)
                            {
                                p.acknowledged_at_ms = Some(timestamp_ms);
                                acked_outgoing = p.direction == MessageDirection::Outgoing;
                            }
                            push_history(
                                &mut guard.persisted.history,
                                HistoryEntry {
                                    id: uuid::Uuid::new_v4().to_string(),
                                    ref_id,
                                    title: format!("{responder_name} 已点击「知道啦」"),
                                    peer_name: responder_name,
                                    direction: MessageDirection::Outgoing,
                                    kind: HistoryKind::Instant,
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
                            if !peer_receipt_allowed(&guard.persisted, &contact_id, &ref_id, &source_kind.clone().unwrap_or(PopupSourceKind::InstantPing)) { return; }
                            let responder_name = contact_label(&guard.persisted, &contact_id, &responder_name);
                            let changed = devices::merge_peer_receipt(&mut guard.persisted, device_sync::NotificationReceipt {
                                ref_id: ref_id.clone(), source_kind: source_kind.unwrap_or(PopupSourceKind::InstantPing), occurrence_key,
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
                                    kind: HistoryKind::Instant,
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

    // Keep up to 30 unacknowledged outgoing pings (no 24h cutoff) so peers who were offline for days
    // receive all missed messages upon booting back up; acknowledged pings leave the retained snapshot.
    let recent_pings: Vec<WireInstantPing> = persisted
        .instant_pings
        .iter()
        .filter(|p| {
            p.direction == MessageDirection::Outgoing
                && p.target_contact_id == contact_id
                && p.acknowledged_at_ms.is_none()
        })
        .take(MAX_SNAPSHOT_UNACKED_PINGS)
        .map(|p| WireInstantPing {
            id: p.id.clone(),
            content: p.content.clone(),
            created_at_ms: p.created_at_ms,
        })
        .collect();

    let (sender_custom_avatar_url, sender_animated_avatar_url) =
        crate::validation::split_animated_avatar(&persisted.profile.custom_avatar_url);
    let snapshot = WireStateSnapshot {
        contact_approval: contact.request_approval.clone(),
        sender_user_id: Some(persisted.device_sync.user_id.clone()),
        notification_receipts: persisted.notification_receipts.iter().filter(|receipt| persisted.instant_pings.iter().any(|p| p.id == receipt.ref_id && p.target_contact_id == contact_id) || persisted.reminders.iter().any(|r| r.id == receipt.ref_id && r.target_contact_id == contact_id)).cloned().collect(),
        reminder_versions: persisted.device_sync.revisions.iter().filter_map(|(key, rev)| key.strip_prefix("reminder:").filter(|_| rev.digest.is_some() && rev.contact_scope.as_deref() == Some(contact_id)).map(|id| (id.to_string(), rev.version.clone()))).collect(),
        deleted_reminders: persisted.device_sync.revisions.iter().filter_map(|(key, rev)| key.strip_prefix("reminder:").filter(|_| rev.digest.is_none() && rev.contact_scope.as_deref() == Some(contact_id)).map(|id| (id.to_string(), rev.version.clone()))).collect(),
        sender_device_id: persisted.profile.device_id.clone(),
        sender_name: persisted.profile.display_name.clone(),
        sender_avatar_id: persisted.profile.avatar_id.clone(),
        sender_custom_avatar_url,
        sender_animated_avatar_url,
        sender_dnd_enabled: persisted.preferences.dnd_enabled,
        reminders,
        recent_pings,
        updated_at_ms: now_ms,
    };

    Some((room, snapshot))
}

/// A contact may only process items sent to that contact, never local reminders
/// or another contact's items. Unknown receipts are not stored speculatively.
fn peer_receipt_allowed(state: &PersistedState, contact_id: &str, ref_id: &str, kind: &PopupSourceKind) -> bool {
    match kind {
        PopupSourceKind::InstantPing => state.instant_pings.iter().any(|p| p.id == ref_id && p.target_contact_id == contact_id && p.direction == MessageDirection::Outgoing),
        PopupSourceKind::ScheduledReminder => state.reminders.iter().any(|r| r.id == ref_id && r.target_contact_id == contact_id && r.direction == MessageDirection::Outgoing),
        PopupSourceKind::ContactRequest | PopupSourceKind::ContactAccepted => false,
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
                popup.header_label = if popup.is_snooze_followup {
                    format!("来自 {name} · 稍后提醒")
                } else {
                    format!("来自 {name}")
                };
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

/// Enqueues a non-preview popup or promotes it directly to `active_popup` if unsuppressed & idle.
fn enqueue_popup(inner: &mut InnerState, mut popup: PopupPayload) -> Option<PopupPayload> {
    popup.auto_expand = inner.persisted.preferences.auto_expand_popup;
    if receipt_blocks(&inner.persisted, &popup, Utc::now().timestamp_millis()) { return None; }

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

    if !is_suppressed(inner) && inner.active_popup.is_none() {
        popup.queued_remaining = inner.persisted.pending_popups.len();
        remember_snooze_delivery(&mut inner.persisted, &popup);
        inner.active_popup = Some(popup.clone());
        return Some(popup);
    }

    popup.queued_remaining = 0;
    inner.latest_pending_arrival = Some(device_sync::popup_key(&popup));
    inner.persisted.pending_popups.push(popup);
    // Keep backlog bounded; drop stale daily items first if cap is exceeded.
    while inner.persisted.pending_popups.len() > MAX_PENDING_POPUPS {
        if let Some(daily_idx) = inner
            .persisted
            .pending_popups
            .iter()
            .position(|p| p.is_daily_reminder)
        {
            inner.persisted.pending_popups.remove(daily_idx);
        } else {
            inner.persisted.pending_popups.remove(0);
        }
    }
    if let Some(ref mut active) = inner.active_popup {
        active.queued_remaining = inner.persisted.pending_popups.len();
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

    if is_suppressed(inner) || inner.active_popup.is_some() {
        return None;
    }
    if inner.persisted.pending_popups.is_empty() {
        return None;
    }

    let mut next = inner.persisted.pending_popups.remove(0);
    next.auto_expand = inner.persisted.preferences.auto_expand_popup;
    next.queued_remaining = inner.persisted.pending_popups.len();
    remember_snooze_delivery(&mut inner.persisted, &next);
    inner.active_popup = Some(next.clone());
    Some(next)
}

fn default_preview_popup(persisted: &PersistedState, now_ms: i64) -> PopupPayload {
    PopupPayload {
        id: format!("preview-{now_ms}"),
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
                    },
                    WireInstantPing {
                        id: "offline-1".to_string(),
                        content: "第一条离线消息".to_string(),
                        created_at_ms: three_days_ago,
                    },
                ],
                updated_at_ms: now,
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
}
