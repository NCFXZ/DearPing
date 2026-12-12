import test from "node:test";
import assert from "node:assert/strict";
import { defaultOnceDateTime, nextDailyTime, onceTimeHasPassed, parseIsoDateOrToday } from "../src/utils/scheduleDefaults.ts";

test("adding daily slots preserves the original defaults and never suggests a duplicate", () => {
  const times = [];
  for (let i = 0; i < 25; i++) {
    const next = nextDailyTime(times);
    assert.match(next, /^(?:[01]\d|2[0-3]):[0-5]\d$/);
    assert.ok(!times.includes(next), next);
    times.push(next);
  }
  assert.deepEqual(times.slice(0, 7), ["11:00", "15:00", "17:00", "20:00", "22:00", "09:00", "18:00"]);
  assert.equal(nextDailyTime(times.filter(t => t !== "17:00")), "17:00");
});

test("daily suggestions stop at a full day and reuse the last remaining minute", () => {
  const day = Array.from({ length: 24 * 60 }, (_, i) =>
    `${String(Math.floor(i / 60)).padStart(2, "0")}:${String(i % 60).padStart(2, "0")}`);
  assert.equal(nextDailyTime(day), null);
  assert.equal(nextDailyTime([...day.slice(0, -1), day[0]]), "23:59");
});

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

test("fall-back defaults remain future local minutes in both occurrences of the repeated hour", () => {
  const previous = process.env.TZ;
  process.env.TZ = "Europe/London";
  try {
    const beforeRollback = Date.parse("2026-10-25T01:45:00+01:00");
    const afterRollback = Date.parse("2026-10-25T01:15:00+00:00");
    for (const [now, time] of [[beforeRollback, "02:15"], [afterRollback, "01:45"]]) {
      const result = defaultOnceDateTime(now);
      assert.deepEqual(result, { date: "2026-10-25", time });
      assert.equal(onceTimeHasPassed(result.date, result.time, now), false);
    }
    process.env.TZ = "Australia/Lord_Howe";
    const halfHourRollback = Date.parse("2026-04-05T01:45:00+11:00");
    assert.deepEqual(defaultOnceDateTime(halfHourRollback), { date: "2026-04-05", time: "02:15" });
  } finally {
    if (previous === undefined) delete process.env.TZ;
    else process.env.TZ = previous;
  }
});

test("the preview accepts the scheduled minute through its final millisecond", () => {
  const finalMillisecond = new Date(2026, 11, 11, 9, 30, 59, 999).getTime();
  assert.equal(onceTimeHasPassed("2026-12-11", "09:30", finalMillisecond), false);
  assert.equal(onceTimeHasPassed("2026-12-11", "09:30", finalMillisecond + 1), true);
});
