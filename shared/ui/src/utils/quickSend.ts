import type { Contact, InstantPing } from "../types";
import { isContactPaired } from "./contactState.ts";

export const LAST_SEND_TARGET_STORAGE_KEY = "dearping.send.lastTarget";

/** Keep the existing menu entries, including contacts with a pairing status to show. */
export function quickSendSelectableContacts(contacts: readonly Contact[]): Contact[] {
  return contacts.filter((c) => c.is_self || !c.pending_request);
}

export function canQuickSendTo(contact: Contact | undefined): boolean {
  return Boolean(contact && (contact.is_self || isContactPaired(contact)));
}

/**
 * Picks the default Quick-Send recipient:
 * 1. The recipient of the most recently sent instant message (`direction !== "incoming"`).
 * 2. Fallback stored target (e.g. last selected in CreateView) if still valid.
 * 3. First paired contact, then the actual self contact, or no selection while loading.
 */
export function pickLastSentRecipient(
  contacts: readonly Contact[],
  instantPings: readonly InstantPing[],
  fallbackTargetId?: string | null
): string {
  const pool = contacts.filter(canQuickSendTo);
  const byId = new Set(pool.map((c) => c.id));

  let latestId: string | null = null;
  let latestTime = -Infinity;
  for (const ping of instantPings) {
    if (ping.direction === "incoming") continue;
    if (!byId.has(ping.target_contact_id)) continue;
    if (ping.created_at_ms >= latestTime) {
      latestTime = ping.created_at_ms;
      latestId = ping.target_contact_id;
    }
  }
  if (latestId) return latestId;

  if (fallbackTargetId && byId.has(fallbackTargetId)) {
    return fallbackTargetId;
  }

  return (
    pool.find((c) => !c.is_self)?.id ??
    pool[0]?.id ??
    ""
  );
}
