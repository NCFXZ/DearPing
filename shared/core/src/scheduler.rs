use crate::domain::{MessageDirection, Reminder, ScheduleRule};
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};

pub const SNOOZE_DURATION_MS: i64 = 10 * 60 * 1000;

/// Validates and normalizes an `"HH:MM"` string.
pub fn normalize_hhmm(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let time = NaiveTime::parse_from_str(trimmed, "%H:%M").ok()?;
    Some(time.format("%H:%M").to_string())
}

/// Validates a `"YYYY-MM-DD"` date string.
pub fn normalize_date(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let date = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").ok()?;
    Some(date.format("%Y-%m-%d").to_string())
}

/// Normalizes a `ScheduleRule` (deduplicates and sorts daily times).
pub fn normalize_schedule_rule(rule: ScheduleRule) -> Result<ScheduleRule, String> {
    match rule {
        ScheduleRule::Daily { times } => {
            let mut normalized: Vec<String> = times
                .iter()
                .filter_map(|t| normalize_hhmm(t))
                .collect();
            normalized.sort();
            normalized.dedup();
            if normalized.is_empty() {
                return Err("请至少添加一个有效的提醒时间（HH:MM）".to_string());
            }
            Ok(ScheduleRule::Daily { times: normalized })
        }
        ScheduleRule::Once { date, time } => {
            let d = normalize_date(&date)
                .ok_or_else(|| "请选择有效的日期（YYYY-MM-DD）".to_string())?;
            let t = normalize_hhmm(&time)
                .ok_or_else(|| "请选择有效的时间（HH:MM）".to_string())?;
            Ok(ScheduleRule::Once { date: d, time: t })
        }
    }
}

pub(crate) fn validate_future_once(schedule: &ScheduleRule, now: NaiveDateTime) -> Result<(), String> {
    if let ScheduleRule::Once { date, time } = schedule {
        let target = NaiveDateTime::parse_from_str(&format!("{date} {time}"), "%Y-%m-%d %H:%M")
            .map_err(|_| "请选择有效的提醒时间")?;
        if target.checked_add_signed(Duration::minutes(1)).is_some_and(|end| end <= now) {
            return Err("once_time_in_past".into());
        }
    }
    Ok(())
}

pub(crate) fn schedule_contains_occurrence(schedule: &ScheduleRule, occurrence: &str) -> bool {
    let Some((day, time)) = occurrence.split_once(' ') else { return false; };
    match schedule {
        ScheduleRule::Once { date, time: scheduled } => day == date && time == scheduled,
        ScheduleRule::Daily { times } => times.iter().any(|scheduled| scheduled == time),
    }
}

/// Computes the next upcoming local datetime for a reminder given `now`.
pub fn next_trigger_local(
    reminder: &Reminder,
    now: NaiveDateTime,
) -> Option<NaiveDateTime> {
    if !reminder.enabled && !(matches!(reminder.schedule, ScheduleRule::Once { .. }) && reminder.snoozed_until_ms.is_some()) {
        return None;
    }

    // If currently snoozed in the future, reflect the snooze target if sooner.
    let snooze_dt = reminder.snoozed_until_ms.and_then(|ms| {
        Local
            .timestamp_millis_opt(ms)
            .single()
            .map(|dt| dt.naive_local())
            .filter(|dt| *dt > now)
    });

    let scheduled_dt = match &reminder.schedule {
        ScheduleRule::Daily { times } => {
            let mut parsed_times: Vec<NaiveTime> = times
                .iter()
                .filter_map(|t| NaiveTime::parse_from_str(t, "%H:%M").ok())
                .collect();
            parsed_times.sort();
            parsed_times.dedup();
            if parsed_times.is_empty() {
                return snooze_dt;
            }

            let today = now.date();
            let current_slot_key = format!("{} {}", today.format("%Y-%m-%d"), now.format("%H:%M"));

            // Find earliest time strictly after current minute (or current minute if not fired yet)
            let mut candidate = None;
            for t in &parsed_times {
                let dt = today.and_time(*t);
                let slot_key = format!("{} {}", today.format("%Y-%m-%d"), t.format("%H:%M"));
                if daily_slot_processed(reminder.last_fired_slot.as_deref(), dt) { continue; }

                if dt > now || slot_key == current_slot_key {
                    candidate = Some(dt);
                    break;
                }
            }

            candidate.or_else(|| {
                let tomorrow = today.checked_add_signed(Duration::days(1))?;
                parsed_times.first().map(|t| tomorrow.and_time(*t))
            })
        }
        ScheduleRule::Once { date, time } => {
            let d = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
            let t = NaiveTime::parse_from_str(time, "%H:%M").ok()?;
            let dt = d.and_time(t);
            let slot_key = format!("{} {}", d.format("%Y-%m-%d"), t.format("%H:%M"));
            if reminder.last_fired_slot.as_deref() == Some(slot_key.as_str()) {
                None
            } else if dt.checked_add_signed(Duration::minutes(1)).is_none_or(|end| now < end) {
                Some(dt)
            } else {
                None
            }
        }
    };

    match (snooze_dt, scheduled_dt) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

/// Formats a human-readable Chinese trigger label matching the reference screenshots:
/// - "今天 15:00"
/// - "明天 11:00"
/// - "11月28日 17:15"
pub fn format_trigger_label(target: NaiveDateTime, now: NaiveDateTime) -> String {
    let today = now.date();
    let tomorrow = today.checked_add_signed(Duration::days(1));
    let hm = target.format("%H:%M");
    if target.date() == today {
        format!("今天 {hm}")
    } else if Some(target.date()) == tomorrow {
        format!("明天 {hm}")
    } else {
        format!("{}月{}日 {hm}", target.month(), target.day())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DueTrigger {
    ScheduledSlot {
        slot_key: String,
        scheduled_at_ms: i64,
        is_daily: bool,
    },
    SnoozeFollowup,
}

fn local_naive_to_epoch_ms(dt: NaiveDateTime, fallback_ms: i64) -> i64 {
    Local
        .from_local_datetime(&dt)
        .earliest()
        .map(|z| z.timestamp_millis())
        .unwrap_or(fallback_ms)
}

/// Daily slots are processed in wall-clock order. A clock rollback (including
/// the autumn DST overlap) must not replay an earlier slot from that day.
fn daily_slot_processed(last: Option<&str>, candidate: NaiveDateTime) -> bool {
    last.and_then(|slot| NaiveDateTime::parse_from_str(slot, "%Y-%m-%d %H:%M").ok())
        .map_or(false, |slot| slot.date() == candidate.date() && slot >= candidate)
}

/// Checks if a reminder should fire locally at `now_ms` / `now_local`.
/// Only `SelfOnly` and `Incoming` reminders trigger popups on the local screen.
///
/// - `Daily`: fires only during the matching current minute (never piles up stale daily reminders after reboot).
/// - `Once`: fires on or after the scheduled time if it hasn't fired yet, so missed one-off reminders
///   during PC shutdown or offline periods are reliably caught up with their original scheduled timestamp.
pub fn check_reminder_due(
    reminder: &Reminder,
    now_local: NaiveDateTime,
    now_ms: i64,
) -> Option<DueTrigger> {
    if !reminder.enabled && !(matches!(reminder.schedule, ScheduleRule::Once { .. }) && reminder.snoozed_until_ms.is_some()) {
        return None;
    }
    if reminder.direction == MessageDirection::Outgoing {
        return None;
    }

    // 1. Check snooze first
    if let Some(snooze_ms) = reminder.snoozed_until_ms {
        if now_ms >= snooze_ms {
            return Some(DueTrigger::SnoozeFollowup);
        }
    }

    check_reminder_slot_due(reminder, now_local, now_ms)
}

pub(crate) fn check_reminder_slot_due(reminder: &Reminder, now_local: NaiveDateTime, now_ms: i64) -> Option<DueTrigger> {
    if !reminder.enabled || reminder.direction == MessageDirection::Outgoing { return None; }
    let today_str = now_local.format("%Y-%m-%d").to_string();
    let hm_str = now_local.format("%H:%M").to_string();
    let current_slot = format!("{today_str} {hm_str}");

    match &reminder.schedule {
        ScheduleRule::Daily { times } => {
            let scheduled_dt = NaiveTime::parse_from_str(&hm_str, "%H:%M")
                .ok().map(|t| now_local.date().and_time(t)).unwrap_or(now_local);
            if daily_slot_processed(reminder.last_fired_slot.as_deref(), scheduled_dt) {
                return None;
            }
            if times.iter().any(|t| t == &hm_str) {
                Some(DueTrigger::ScheduledSlot {
                    slot_key: current_slot,
                    scheduled_at_ms: local_naive_to_epoch_ms(scheduled_dt, now_ms),
                    is_daily: true,
                })
            } else {
                None
            }
        }
        ScheduleRule::Once { date, time } => {
            let d = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
            let t = NaiveTime::parse_from_str(time, "%H:%M").ok()?;
            let target_dt = d.and_time(t);
            let target_slot = format!("{} {}", d.format("%Y-%m-%d"), t.format("%H:%M"));
            if reminder.last_fired_slot.as_deref() == Some(target_slot.as_str()) {
                return None;
            }
            if now_local >= target_dt {
                Some(DueTrigger::ScheduledSlot {
                    slot_key: target_slot,
                    scheduled_at_ms: local_naive_to_epoch_ms(target_dt, now_ms),
                    is_daily: false,
                })
            } else {
                None
            }
        }
    }
}

/// Returns a concise Chinese timezone display label (e.g. "中国标准时间" for UTC+8, or "UTC+09:00").
pub fn local_timezone_label() -> String {
    let offset_secs = Local::now().offset().local_minus_utc();
    if offset_secs == 8 * 3600 {
        "中国标准时间".to_string()
    } else {
        let sign = if offset_secs >= 0 { '+' } else { '-' };
        let abs = offset_secs.abs();
        let h = abs / 3600;
        let m = (abs % 3600) / 60;
        format!("UTC{sign}{h:02}:{m:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extreme_dates_do_not_overflow_when_computing_or_formatting_next_trigger() {
        let mut reminder=sample_daily_reminder(MessageDirection::Incoming);
        let max=NaiveDate::MAX.and_hms_opt(23,59,59).unwrap();
        assert!(next_trigger_local(&reminder,max).is_none());
        let label=format_trigger_label(max,max);assert!(label.starts_with("今天"));
        reminder.schedule=ScheduleRule::Once{date:NaiveDate::MAX.format("%Y-%m-%d").to_string(),time:"23:59".into()};
        assert!(next_trigger_local(&reminder,Local::now().naive_local()).is_some());
    }

    fn sample_daily_reminder(direction: MessageDirection) -> Reminder {
        Reminder {
            id: "r1".to_string(),
            title: "记得喝水!!!".to_string(),
            sender_device_id: "dev-a".to_string(),
            sender_name: "CR".to_string(),
            sender_avatar_id: "girl_warm".to_string(),
            sender_custom_avatar_url: None,
            target_contact_id: "self".to_string(),
            target_name: "老公".to_string(),
            direction,
            schedule: ScheduleRule::Daily {
                times: vec!["11:00".to_string(), "15:00".to_string(), "17:00".to_string()],
            },
            enabled: true,
            created_at_ms: 0,
            updated_at_ms: 0,
            last_fired_slot: None,
            snoozed_until_ms: None,
        }
    }

    #[test]
    fn once_display_and_validation_use_the_same_minute_boundary() {
        let mut reminder = sample_daily_reminder(MessageDirection::SelfOnly);
        reminder.schedule = ScheduleRule::Once { date: "2028-02-29".into(), time: "23:59".into() };
        let start = NaiveDate::from_ymd_opt(2028, 2, 29).unwrap().and_hms_opt(23, 59, 0).unwrap();
        let end = start + Duration::minutes(1);
        let last_ms = end - Duration::milliseconds(1);
        assert!(validate_future_once(&reminder.schedule, last_ms).is_ok());
        assert_eq!(next_trigger_local(&reminder, last_ms), Some(start));
        assert_eq!(validate_future_once(&reminder.schedule, end).unwrap_err(), "once_time_in_past");
        assert!(next_trigger_local(&reminder, end).is_none());
        // Expired one-time reminders still catch up after shutdown.
        assert!(matches!(check_reminder_slot_due(&reminder, end, 0), Some(DueTrigger::ScheduledSlot { .. })));
    }

    #[test]
    fn daily_next_trigger_rolls_to_tomorrow_after_last_slot() {
        let r = sample_daily_reminder(MessageDirection::SelfOnly);
        let now = NaiveDate::from_ymd_opt(2026, 11, 25)
            .unwrap()
            .and_hms_opt(18, 7, 0)
            .unwrap();
        let next = next_trigger_local(&r, now).unwrap();
        assert_eq!(format_trigger_label(next, now), "明天 11:00");
    }

    #[test]
    fn outgoing_reminder_never_fires_locally() {
        let r = sample_daily_reminder(MessageDirection::Outgoing);
        let now = NaiveDate::from_ymd_opt(2026, 11, 25)
            .unwrap()
            .and_hms_opt(11, 0, 5)
            .unwrap();
        assert_eq!(check_reminder_due(&r, now, 1000), None);
    }

    #[test]
    fn incoming_reminder_fires_once_per_slot_and_supports_snooze() {
        let mut r = sample_daily_reminder(MessageDirection::Incoming);
        let now = NaiveDate::from_ymd_opt(2026, 11, 25)
            .unwrap()
            .and_hms_opt(11, 0, 12)
            .unwrap();
        let trigger = check_reminder_due(&r, now, 1_000_000);
        assert!(matches!(
            trigger,
            Some(DueTrigger::ScheduledSlot {
                ref slot_key,
                is_daily: true,
                ..
            }) if slot_key == "2026-11-25 11:00"
        ));

        r.last_fired_slot = Some("2026-11-25 11:00".to_string());
        assert_eq!(check_reminder_due(&r, now, 1_005_000), None);

        // Snooze 10 minutes
        r.snoozed_until_ms = Some(1_000_000 + SNOOZE_DURATION_MS);
        assert_eq!(check_reminder_due(&r, now, 1_000_000 + SNOOZE_DURATION_MS - 1), None);
        assert_eq!(
            check_reminder_due(&r, now, 1_000_000 + SNOOZE_DURATION_MS),
            Some(DueTrigger::SnoozeFollowup)
        );
    }

    #[test]
    fn missed_once_reminder_fires_after_shutdown_with_original_slot() {
        let mut r = sample_daily_reminder(MessageDirection::Incoming);
        r.schedule = ScheduleRule::Once {
            date: "2026-11-24".to_string(),
            time: "18:30".to_string(),
        };
        let next_day = NaiveDate::from_ymd_opt(2026, 11, 25)
            .unwrap()
            .and_hms_opt(9, 15, 0)
            .unwrap();
        let trigger = check_reminder_due(&r, next_day, 2_000_000);
        assert!(matches!(
            trigger,
            Some(DueTrigger::ScheduledSlot {
                ref slot_key,
                is_daily: false,
                ..
            }) if slot_key == "2026-11-24 18:30"
        ));

        r.last_fired_slot = Some("2026-11-24 18:30".to_string());
        assert_eq!(check_reminder_due(&r, next_day, 2_005_000), None);
    }

    #[test]
    fn snoozed_delivered_once_reminder_keeps_its_next_trigger_visible() {
        let mut r=sample_daily_reminder(MessageDirection::SelfOnly);
        let now=Local::now();let until=now+Duration::minutes(5);
        r.schedule=ScheduleRule::Once{date:now.format("%Y-%m-%d").to_string(),time:now.format("%H:%M").to_string()};
        r.last_fired_slot=Some(now.format("%Y-%m-%d %H:%M").to_string());r.enabled=false;r.snoozed_until_ms=Some(until.timestamp_millis());
        assert_eq!(next_trigger_local(&r,now.naive_local()),Some(Local.timestamp_millis_opt(until.timestamp_millis()).single().unwrap().naive_local()));
        assert_eq!(check_reminder_due(&r,until.naive_local(),until.timestamp_millis()),Some(DueTrigger::SnoozeFollowup));
        r.snoozed_until_ms=None;assert!(next_trigger_local(&r,now.naive_local()).is_none());
    }

    #[test]
    fn daily_wall_clock_slots_roll_over_leap_day_and_do_not_repeat_a_processed_minute() {
        let mut r=sample_daily_reminder(MessageDirection::Incoming);
        r.schedule=normalize_schedule_rule(ScheduleRule::Daily{times:vec!["00:00".into(),"00:00".into(),"bad".into()]}).unwrap();
        let before=NaiveDate::from_ymd_opt(2028,2,28).unwrap().and_hms_opt(23,59,59).unwrap();
        let midnight=NaiveDate::from_ymd_opt(2028,2,29).unwrap().and_hms_opt(0,0,0).unwrap();
        assert_eq!(next_trigger_local(&r,before),Some(midnight));
        assert!(matches!(check_reminder_due(&r,midnight,0),Some(DueTrigger::ScheduledSlot{..})));
        r.last_fired_slot=Some("2028-02-29 00:00".into());
        assert!(check_reminder_due(&r,midnight,3_600_000).is_none());
        assert_eq!(next_trigger_local(&r,midnight).unwrap().date(),NaiveDate::from_ymd_opt(2028,3,1).unwrap());
        assert!(normalize_date("2026-02-29").is_none());
    }

    #[test]
    fn daily_clock_rollback_does_not_replay_an_earlier_processed_slot() {
        let mut r=sample_daily_reminder(MessageDirection::Incoming);
        r.schedule=ScheduleRule::Daily{times:vec!["01:30".into(),"01:50".into(),"02:00".into()]};
        r.last_fired_slot=Some("2026-10-25 01:50".into());
        let rolled_back=NaiveDate::from_ymd_opt(2026,10,25).unwrap().and_hms_opt(1,30,15).unwrap();
        assert!(check_reminder_due(&r,rolled_back,0).is_none());
        assert_eq!(next_trigger_local(&r,rolled_back),Some(rolled_back.date().and_hms_opt(2,0,0).unwrap()));
        r.last_fired_slot=Some("2026-10-25 01:30".into());
        assert!(matches!(check_reminder_due(&r,rolled_back.date().and_hms_opt(1,50,15).unwrap(),0),Some(DueTrigger::ScheduledSlot{..})));
    }
}
