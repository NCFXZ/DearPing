/** Keep the default once-only date and time on the same future local instant. */
export function defaultOnceDateTime(nowMs: number = Date.now()): { date: string; time: string } {
  const next = new Date(nowMs + 30 * 60 * 1000);
  const pad = (value: number) => String(value).padStart(2, "0");
  return {
    date: `${next.getFullYear()}-${pad(next.getMonth() + 1)}-${pad(next.getDate())}`,
    time: `${pad(next.getHours())}:${pad(next.getMinutes())}`,
  };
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
