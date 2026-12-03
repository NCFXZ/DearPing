import type { Contact, HistoryEntry, InstantPing } from "../types";
import { isContactPaired } from "./contactState.ts";

export interface ResendDraft { content: string; targetContactId: string }
export type HistoryResendAction =
  | { visible: false }
  | { visible: true; reason: "messageMissing" | "recipientUnavailable" }
  | { visible: true; draft: ResendDraft };

export function isResendRecipientAvailable(contact: Contact | undefined): boolean {
  return Boolean(contact && (contact.is_self || isContactPaired(contact)));
}

/** History text is a display label; resend must use the original outgoing message. */
export function historyResendAction(item: HistoryEntry, pings: readonly InstantPing[], contacts: readonly Contact[]): HistoryResendAction {
  if (item.kind !== "instant" || item.direction === "incoming") return { visible: false };
  const ping = pings.find(p => p.id === item.ref_id && p.direction !== "incoming");
  if (!ping?.content.trim()) return { visible: true, reason: "messageMissing" };
  const contact = contacts.find(c => c.id === ping.target_contact_id);
  if (!contact || !isResendRecipientAvailable(contact)) return { visible: true, reason: "recipientUnavailable" };
  return { visible: true, draft: { content: ping.content, targetContactId: contact.id } };
}
