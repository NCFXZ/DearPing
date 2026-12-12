import test from "node:test";
import assert from "node:assert/strict";
import { reminderState } from "../src/utils/reminderState.ts";

const now = new Date(2026, 11, 11, 10, 0, 10).getTime();
const once = { type: "once", date: "2026-12-11", time: "09:00" };
const fired = { schedule: once, enabled: false, last_fired_slot: "2026-12-11 09:00" };

test("a fired once reminder stays active only while it has a pending snooze", () => {
  assert.equal(reminderState({ ...fired, snoozed_until_ms: now + 600_000 }, now), "active");
  assert.equal(reminderState({ ...fired, snoozed_until_ms: now - 1 }, now), "active");
  assert.equal(reminderState(fired, now), "triggered");
  assert.equal(reminderState({ ...fired, enabled: true }, now), "triggered");
});

test("a manually paused once reminder can resume through its scheduled minute", () => {
  assert.equal(reminderState({ schedule: once, enabled: false }, now), "expiredPaused");
  for (const time of ["10:00", "10:30"]) {
    const schedule = { ...once, time };
    assert.equal(reminderState({ ...fired, schedule }, now), "paused");
    assert.equal(reminderState({ schedule, enabled: true }, now), "active");
  }
  assert.equal(reminderState({ schedule: { type: "daily", times: ["09:00"] }, enabled: false }, now), "paused");
});
