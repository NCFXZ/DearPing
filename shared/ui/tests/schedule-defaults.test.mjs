import test from "node:test";
import assert from "node:assert/strict";
import { defaultOnceDateTime, parseIsoDateOrToday } from "../src/utils/scheduleDefaults.ts";

test("default once-only time remains thirty minutes ahead on an ordinary day", () => {
  const now = new Date(2026, 11, 3, 10, 5);
  assert.deepEqual(defaultOnceDateTime(now.getTime()), { date: "2026-12-03", time: "10:35" });
});

test("calendar rejects damaged, overflowing and impossible dates before opening its month formatter", () => {
  const today = new Date(2026, 11, 3, 12, 34);
  for (const value of ["999999999-12-31", "Infinity-01-01", "2026-13-01", "2026-02-29", "2026-02-30", "2026-00-01", "2026-01-00", "2026-1-1", "", null]) {
    const parsed = parseIsoDateOrToday(value, today);
    assert.equal(parsed.getTime(), today.getTime(), String(value));
    assert.notEqual(parsed, today, "fallback must not expose the caller's mutable Date");
    assert.doesNotThrow(() => new Intl.DateTimeFormat("en", {month:"long",year:"numeric"}).format(parsed));
  }
  for (const value of ["2028-02-29", "0099-01-01", "0000-01-01", "9999-12-31"]) {
    const parsed = parseIsoDateOrToday(value, today);
    assert.deepEqual([parsed.getFullYear(), parsed.getMonth()+1, parsed.getDate()],value.split("-").map(Number));
  }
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
