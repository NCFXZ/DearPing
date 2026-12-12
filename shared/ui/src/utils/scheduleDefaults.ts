function localDateTime(ms: number): { date: string; time: string } {
  const next = new Date(ms);
  const pad = (value: number) => String(value).padStart(2, "0");
  return {
    date: `${next.getFullYear()}-${pad(next.getMonth() + 1)}-${pad(next.getDate())}`,
    time: `${pad(next.getHours())}:${pad(next.getMinutes())}`,
  };
}

/** The host deduplicates daily times, so every suggested slot must be new. */
export function nextDailyTime(times: readonly string[]): string | null {
  const used = new Set(times);
  const preferred = ["11:00", "15:00", "17:00", "20:00", "22:00", "09:00", "18:00"];
  const next = preferred.find(time => !used.has(time));
  if (next) return next;
  // Try the remaining whole hours before suggesting a time between hours.
  for (let minute = 0; minute < 60; minute++) {
    for (let hour = 0; hour < 24; hour++) {
      const time = `${String((hour + 9) % 24).padStart(2, "0")}:${String(minute).padStart(2, "0")}`;
      if (!used.has(time)) return time;
    }
  }
  return null;
}

/** Keep the default once-only date and time on the same future local instant. */
export function defaultOnceDateTime(nowMs: number = Date.now()) {
  const next = localDateTime(nowMs + 30 * 60 * 1000);
  const current = localDateTime(nowMs);
  if (next.date > current.date || (next.date === current.date && next.time > current.time)) return next;
  // A backward clock change can put the absolute +30 minute result at or before the
  // current wall-clock minute. Once schedules have no offset to disambiguate.
  const wallClock = new Date(nowMs);
  wallClock.setMinutes(wallClock.getMinutes() + 30);
  return localDateTime(wallClock.getTime());
}

/** The scheduler accepts the entire scheduled local minute. */
export function onceTimeHasPassed(date: string, time: string, nowMs: number = Date.now()): boolean {
  const now = localDateTime(nowMs);
  return date < now.date || (date === now.date && time < now.time);
}

/** A damaged saved date must not put the calendar or Intl formatter on NaN. */
export function parseIsoDateOrToday(value: unknown, today: Date = new Date()): Date {
  const match = typeof value === "string" ? /^(\d{4})-(\d{2})-(\d{2})$/.exec(value) : null;
  if (match) {
    const [year, month, day] = match.slice(1).map(Number);
    const parsed = new Date(0);
    // setFullYear also preserves years 0000–0099 instead of shifting them to 1900.
    parsed.setFullYear(year, month - 1, day);
    parsed.setHours(0, 0, 0, 0);
    if (parsed.getFullYear() === year && parsed.getMonth() === month - 1 && parsed.getDate() === day) return parsed;
  }
  return new Date(today.getTime());
}
