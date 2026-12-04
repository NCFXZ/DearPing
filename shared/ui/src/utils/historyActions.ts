import type { Contact, HistoryEntry, InstantPing, ReminderView } from "../types";
import { isContactPaired } from "./contactState.ts";

export interface ResendDraft { content: string; targetContactId: string }
export type HistoryResendAction =
  | { visible: false }
  | { visible: true; reason: "messageMissing" | "recipientUnavailable" }
  | { visible: true; draft: ResendDraft };

export interface ReplyDraft { targetContactId: string; replyToId: string; replyToMessage: string }
export type HistoryReplyAction =
  | { visible: false }
  | { visible: true; reason: "messageMissing" | "recipientUnavailable" }
  | { visible: true; draft: ReplyDraft };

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

/** Received messages/reminders can be replied to from History; prepares a Send draft with reply context. */
export function historyReplyAction(
  item: HistoryEntry,
  pings: readonly InstantPing[],
  reminders: readonly ReminderView[],
  contacts: readonly Contact[],
): HistoryReplyAction {
  if (item.direction !== "incoming") return { visible: false };
  const ping =
    pings.find(p => p.id === item.ref_id && p.direction === "incoming") ??
    pings.find(p => p.id === item.ref_id && p.direction === "self_only");
  if (ping) {
    const message = ping.content.trim();
    if (!message) return { visible: true, reason: "messageMissing" };
    const contact = contacts.find(c => c.id === ping.target_contact_id);
    if (!contact || !isResendRecipientAvailable(contact)) return { visible: true, reason: "recipientUnavailable" };
    return { visible: true, draft: { targetContactId: contact.id, replyToId: ping.id, replyToMessage: message } };
  }
  const reminder =
    reminders.find(r => r.id === item.ref_id && r.direction === "incoming") ??
    reminders.find(r => r.id === item.ref_id && r.direction === "self_only");
  if (reminder) {
    const message = item.title.trim() || reminder.title.trim();
    if (!message) return { visible: true, reason: "messageMissing" };
    const contact = contacts.find(c => c.id === reminder.target_contact_id);
    if (!contact || !isResendRecipientAvailable(contact)) return { visible: true, reason: "recipientUnavailable" };
    return { visible: true, draft: { targetContactId: contact.id, replyToId: reminder.id, replyToMessage: message } };
  }
  return { visible: true, reason: "messageMissing" };
}
