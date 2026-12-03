import type { InstantPing } from "../types";

export interface RecentMessageDismissal { text: string; sentAt: number }

export function parseRecentDismissals(raw: string | null): RecentMessageDismissal[] {
  try {
    const value: unknown = JSON.parse(raw ?? "[]");
    return Array.isArray(value) ? value.filter((item): item is RecentMessageDismissal => typeof item?.text === "string" && Number.isFinite(item?.sentAt)).slice(-120) : [];
  } catch { return []; }
}

/** Hide all existing copies of this shortcut; a later send makes it eligible again. */
export function dismissRecentMessage(pings: readonly InstantPing[], text: string, dismissed: readonly RecentMessageDismissal[]): RecentMessageDismissal[] {
  const sentAt = Math.max(...pings.filter(p => p.direction !== "incoming" && p.content.trim() === text).map(p => p.created_at_ms));
  if (!Number.isFinite(sentAt)) return [...dismissed];
  return [...dismissed.filter(item => item.text !== text), { text, sentAt }].slice(-120);
}

/** Latest messages sent by this device, independent of recipient and delivery status. */
export function recentSentMessages(pings: readonly InstantPing[], dismissed: readonly RecentMessageDismissal[] = []): string[] {
  const seen = new Set<string>(), result: string[] = [];
  for (const ping of [...pings].filter(p => p.direction !== "incoming").sort((a, b) => b.created_at_ms - a.created_at_ms)) {
    const text = ping.content.trim();
    if (!text || seen.has(text)) continue;
    seen.add(text);
    if (dismissed.some(item => item.text === text && ping.created_at_ms <= item.sentAt)) continue;
    result.push(text);
    if (result.length >= 3) break;
  }
  return result;
}
