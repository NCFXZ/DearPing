import test from "node:test";
import assert from "node:assert/strict";
import { defaultOnceDateTime } from "../src/utils/scheduleDefaults.ts";

test("default once-only time remains thirty minutes ahead on an ordinary day", () => {
  const now = new Date(2026, 11, 3, 10, 5);
  assert.deepEqual(defaultOnceDateTime(now.getTime()), { date: "2026-12-03", time: "10:35" });
});

test("late-night defaults advance the date together with the time across month, leap and year boundaries", () => {
  for (const [now, date] of [
    [new Date(2026, 11, 3, 23, 45), "2026-12-04"],
    [new Date(2026, 3, 30, 23, 45), "2026-05-01"],
    [new Date(2028, 1, 28, 23, 45), "2028-02-29"],
    [new Date(2028, 1, 29, 23, 45), "2028-03-01"],
    [new Date(2026, 11, 31, 23, 45), "2027-01-01"],
  ]) {
    const result = defaultOnceDateTime(now.getTime());
    assert.deepEqual(result, { date, time: "00:15" });
    assert.equal(new Date(`${result.date}T${result.time}`).getTime() - now.getTime(), 30 * 60 * 1000);
  }
});
