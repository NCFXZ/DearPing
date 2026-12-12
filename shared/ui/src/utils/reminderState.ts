import type { ReminderView } from "../types";
import { onceTimeHasPassed } from "./scheduleDefaults.ts";

export function reminderState(reminder: ReminderView, nowMs: number = Date.now()) {
  const { enabled, schedule, last_fired_slot, snoozed_until_ms } = reminder;
  if (schedule.type === "once") {
    if (snoozed_until_ms != null) return "active";
    if (last_fired_slot === `${schedule.date} ${schedule.time}`) return "triggered";
    if (!enabled && onceTimeHasPassed(schedule.date, schedule.time, nowMs)) return "expiredPaused";
  }
  return enabled ? "active" : "paused";
}
