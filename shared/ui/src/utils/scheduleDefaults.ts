/** Keep the default once-only date and time on the same future local instant. */
export function defaultOnceDateTime(nowMs: number = Date.now()): { date: string; time: string } {
  const next = new Date(nowMs + 30 * 60 * 1000);
  const pad = (value: number) => String(value).padStart(2, "0");
  return {
    date: `${next.getFullYear()}-${pad(next.getMonth() + 1)}-${pad(next.getDate())}`,
    time: `${pad(next.getHours())}:${pad(next.getMinutes())}`,
  };
}
