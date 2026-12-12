use super::*;
use crate::domain::DeferredReminder;

pub(super) fn scheduled_popup(
    reminder: &Reminder,
    occurrence: String,
    created_at_ms: i64,
    is_snooze_followup: bool,
    auto_expand: bool,
) -> PopupPayload {
    PopupPayload {
        id: reminder.id.clone(),
        occurrence_key: Some(occurrence),
        source_kind: PopupSourceKind::ScheduledReminder,
        header_label: if is_snooze_followup { "定时提醒 · 稍后提醒" } else { "定时提醒" }.into(),
        message: reminder.title.clone(),
        avatar_id: reminder.sender_avatar_id.clone(),
        custom_avatar_url: reminder.sender_custom_avatar_url.clone(),
        sender_name: reminder.sender_name.clone(),
        created_at_ms,
        is_snooze_followup,
        origin_contact_id: Some(reminder.target_contact_id.clone()),
        auto_expand,
        is_preview: false,
        is_default_preview: false,
        queued_remaining: 0,
        is_daily_reminder: matches!(reminder.schedule, ScheduleRule::Daily { .. }),
        relation: None,
        reply_to_message: None,
    }
}

pub(super) fn limit_pending_popups(state: &mut PersistedState, preserve_front: bool) {
    while state.pending_popups.len() > MAX_PENDING_POPUPS {
        let pending = &mut state.pending_popups;
        // A previously open popup goes back to the front during privacy or restart.
        let offset = usize::from(preserve_front);
        let candidates = &pending[offset..];
        if let Some(index) = candidates.iter().position(|popup| popup.is_daily_reminder) {
            pending.remove(offset + index);
        } else if let Some(index) = candidates.iter().position(|popup| popup.source_kind == PopupSourceKind::InstantPing) {
            state.deferred_overflow_pings.insert(pending.remove(offset + index).id);
        } else if let Some(index) = candidates.iter().rposition(|popup| popup.source_kind == PopupSourceKind::ScheduledReminder && !popup.is_preview) {
            // Keep earlier one-time slots in FIFO order. At most one compact entry
            // survives per reminder, even if its snooze is due during suppression.
            let popup = pending.remove(offset + index);
            if let Some(occurrence) = popup.occurrence_key {
                state.deferred_once_reminders.retain(|entry| entry.reminder_id != popup.id);
                state.deferred_once_reminders.push(DeferredReminder {
                    reminder_id: popup.id, occurrence, created_at_ms: popup.created_at_ms,
                    is_snooze_followup: popup.is_snooze_followup,
                });
            }
        } else {
            pending.remove(offset);
        }
    }
}

pub(super) fn next_deferred_once(inner: &InnerState, now_ms: i64) -> Option<(usize, PopupPayload)> {
    let state = &inner.persisted;
    if state.preferences.dnd_enabled || inner.runtime_suppressed { return None; }
    state.deferred_once_reminders.iter().enumerate().find_map(|(index, entry)| {
        let reminder = state.reminders.iter().find(|reminder| reminder.id == entry.reminder_id)?;
        if reminder.direction == MessageDirection::Outgoing || !matches!(reminder.schedule, ScheduleRule::Once { .. })
            || !schedule_contains_occurrence(&reminder.schedule, &entry.occurrence) { return None; }
        let popup = scheduled_popup(reminder, entry.occurrence.clone(), entry.created_at_ms,
            entry.is_snooze_followup, state.preferences.auto_expand_popup);
        (can_present_popup(inner, &popup) && !receipt_blocks(state, &popup, now_ms)).then_some((index, popup))
    })
}

/// A pause handles the occurrences already waiting on this computer. Using
/// occurrence receipts lets peers that skip directly to a later resume still
/// suppress these slots, without affecting any future day.
pub(super) fn cancel_pending_occurrences(
    inner: &mut InnerState, reminder_id: &str, fired_once: Option<String>, now_ms: i64,
) {
    let state = &mut inner.persisted;
    let pending = inner.active_popup.iter().chain(&state.pending_popups)
        .filter(|popup| !popup.is_preview && popup.source_kind == PopupSourceKind::ScheduledReminder && popup.id == reminder_id)
        .filter_map(|popup| popup.occurrence_key.clone());
    let snoozed = state.notification_receipts.iter()
        .filter(|receipt| receipt.source_kind == PopupSourceKind::ScheduledReminder && receipt.ref_id == reminder_id
            && receipt.status == ReceiptStatus::Snoozed)
        .filter_map(|receipt| receipt.occurrence_key.clone());
    let slots: HashSet<_> = pending.chain(snoozed).chain(fired_once).collect();
    for occurrence in slots {
        devices::merge_peer_receipt(state, device_sync::NotificationReceipt {
            ref_id: reminder_id.into(), source_kind: PopupSourceKind::ScheduledReminder,
            occurrence_key: Some(occurrence), status: ReceiptStatus::Acknowledged,
            timestamp_ms: now_ms, snoozed_until_ms: None,
        });
    }
}
