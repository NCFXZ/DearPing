import type { Contact, RelationKind } from "../types";

/** A pending request already has a channel secret, but has not been accepted. */
export function isContactPaired(contact?: Contact | null): boolean {
  return Boolean(contact && (contact.is_paired ?? contact.pairing_secret.trim()) && !contact.pending_request);
}

export function contactRemark(contact: Contact | null): string {
  return contact?.name_is_remark === false ? "" : contact?.name ?? "";
}

export type ContactSaveIntent = "save" | "request" | "invalidCode";
export function contactSaveIntent(contact: Contact | null, draft: { name: string; relation: RelationKind; friendCode: string }): ContactSaveIntent {
  if (isContactPaired(contact)) return "save";
  const pending = contact?.pending_request;
  const code = draft.friendCode.trim();
  const codeChanged = code !== (pending?.friend_code ?? "");
  const relationChanged = draft.relation !== (contact && contact.relation !== "self_user" ? contact.relation : "partner");
  const nameChanged = draft.name.trim() !== contactRemark(contact).trim();
  if (pending && !code && (codeChanged || relationChanged)) return "invalidCode";
  if (code && !(pending && !codeChanged && !relationChanged && nameChanged)) return "request";
  return "save";
}
