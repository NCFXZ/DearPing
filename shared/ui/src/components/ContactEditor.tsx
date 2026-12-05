import React, { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import { useI18n } from "../i18n";
import type { AppStateSnapshot, Contact, RelationKind } from "../types";
import { usePresence } from "../utils/motion";
import { contactRemark, contactSaveIntent, isContactPaired } from "../utils/contactState";
import { Collapse } from "./Collapse";
import { ConfirmSheet } from "./ConfirmSheet";
import { IconClock } from "./Icons";
import { SegmentedPill } from "./SegmentedPill";

interface ContactEditorProps {
  /** null = 添加新对象 */
  contact: Contact | null;
  onSaved: (next: AppStateSnapshot, message: string) => void;
  onRemoved: (next: AppStateSnapshot, message: string) => void;
  onDirtyChange?: (dirty: boolean) => void;
}

/**
 * 「我们 › 伴侣与亲友 › 编辑对象」三级页：返回 / Esc 由顶栏统一处理。
 * 新对象与未配对对象填对方的好友码发出请求，对方同意后双方自动配对；
 * 已配对对象只改备注名与关系。
 */
export const ContactEditor: React.FC<ContactEditorProps> = ({
  contact,
  onSaved,
  onRemoved,
  onDirtyChange,
}) => {
  const { t, localizeError } = useI18n();
  const pending = contact?.pending_request ?? null;
  const paired = isContactPaired(contact);
  const initialRelation: RelationKind =
    contact && contact.relation !== "self_user" ? contact.relation : "partner";
  const initialCode = pending?.friend_code ?? "";
  const initialName = contactRemark(contact);
  const [nameDraft, setNameDraft] = useState<string | null>(null);
  const [relationDraft, setRelationDraft] = useState<RelationKind | null>(null);
  const [codeDraft, setCodeDraft] = useState<string | null>(null);
  const name = nameDraft ?? initialName;
  const relation = relationDraft ?? initialRelation;
  const code = paired ? "" : codeDraft ?? initialCode;
  const [saving, setSaving] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [feedback, setFeedback] = useState<string | null>(null);
  const feedbackTimerRef = useRef<number | undefined>(undefined);
  const feedbackToast = usePresence(feedback);

  const showFeedback = (msg: string) => {
    window.clearTimeout(feedbackTimerRef.current);
    setFeedback(msg);
    feedbackTimerRef.current = window.setTimeout(() => setFeedback(null), 2200);
  };

  useEffect(() => () => window.clearTimeout(feedbackTimerRef.current), []);

  const relationOptions = useMemo<{ value: RelationKind; label: string }[]>(
    () => [
      { value: "partner", label: t.relations.partner },
      { value: "family", label: t.relations.family },
      { value: "friend", label: t.relations.friend },
    ],
    [t]
  );

  const nameChanged = name.trim() !== initialName.trim();
  const relationChanged = relation !== initialRelation;
  const codeChanged = code.trim() !== initialCode;
  const dirty = nameChanged || relationChanged || codeChanged;
  useEffect(() => {
    onDirtyChange?.(dirty && !saving);
  }, [dirty, saving, onDirtyChange]);

  // 只有好友才有昵称可用作默认名称。
  const remarkOptional = paired || Boolean(pending || code.trim());
  // 主操作：填了好友码就发 / 重发请求；等待中仅改备注时原地保存，不打扰对方
  const saveIntent = contactSaveIntent(contact, { name, relation, friendCode: code });
  const sendsRequest = saveIntent === "request";
  const primaryLabel = sendsRequest ? (pending ? t.friends.resend : t.friends.send) : t.saveContact;
  const canSave = !saving && (remarkOptional || Boolean(name.trim())) && (!contact || dirty || sendsRequest);

  const handleSave = async () => {
    if (!canSave) return;
    setSaving(true);
    try {
      if (saveIntent === "invalidCode") throw "invalid_friend_code";
      if (sendsRequest) {
        const next = await api.sendContactRequest({
          contact_id: contact?.id ?? null,
          name,
          relation,
          friend_code: code.trim(),
        });
        onSaved(next, t.friends.sent);
        return;
      }
      const next = contact
        ? await api.patchContact({
            id: contact.id,
            ...(nameChanged ? { name } : {}),
            ...(relationChanged ? { relation } : {}),
          })
        : await api.upsertContact({ name, relation, avatar_id: "", pairing_secret: "" });
      onSaved(next, t.feedbackSavedContact);
    } catch (err) {
      setSaving(false);
      showFeedback(localizeError(err, t.feedbackSaveFailed));
    }
  };

  const handleRemove = async () => {
    if (!contact) return;
    setConfirmRemove(false);
    setSaving(true);
    try {
      const next = await api.deleteContact(contact.id);
      onRemoved(
        next,
        pending ? t.friends.withdrawn : paired ? t.feedbackUnpairedContact : t.feedbackRemovedContact
      );
    } catch (err) {
      setSaving(false);
      showFeedback(localizeError(err, t.feedbackDeleteFailed));
    }
  };

  return (
    <div className="dp-settings-view">
      {feedbackToast.item && (
        <Collapse closing={feedbackToast.closing}>
          <div className="dp-settings-toast" role="status" aria-live="polite">
            {feedbackToast.item}
          </div>
        </Collapse>
      )}

      <div className="dp-settings-body">
        <div className="dp-settings-section">
          <div className="dp-field-group">
            <label htmlFor="dp-contact-name">{t.contactNameLabel}</label>
            <input
              id="dp-contact-name"
              className="dp-text-input"
              value={name}
              onChange={(e) => setNameDraft(e.target.value === initialName ? null : e.target.value)}
              placeholder={remarkOptional ? t.contactRemarkPlaceholder : t.contactNamePlaceholder}
              maxLength={16}
              disabled={saving}
            />
          </div>

          <div className="dp-field-group">
            <label>{t.relationLabel}</label>
            <SegmentedPill
              ariaLabel={t.relationLabel}
              className="dp-segment-3"
              value={relation}
              onChange={(value) => setRelationDraft(value === initialRelation ? null : value)}
              options={relationOptions}
              disabled={saving}
            />
          </div>

          {!paired && (
            <div className="dp-field-group">
              <label htmlFor="dp-contact-code">{t.friends.inputLabel}</label>
              <input
                id="dp-contact-code"
                className="dp-text-input dp-mono"
                value={code}
                onChange={(e) => {
                  const value = e.target.value.toUpperCase();
                  setCodeDraft(value === initialCode ? null : value);
                }}
                placeholder="DPF2-…"
                autoComplete="off"
                spellCheck={false}
                maxLength={96}
                disabled={saving}
              />
              {pending ? (
                <p className="dp-helper-text dp-pending-status" role="status">
                  <IconClock size={12} />
                  <span>{t.friends.waiting}</span>
                </p>
              ) : (
                <p className="dp-helper-text">{t.friends.inputHint}</p>
              )}
            </div>
          )}
        </div>
      </div>

      <div className="dp-settings-footer dp-editor-footer-split">
        {contact && (
          <button
            type="button"
            className="dp-soft-btn danger"
            disabled={saving}
            onClick={() => setConfirmRemove(true)}
          >
            {pending ? t.friends.withdraw : paired ? t.unpairContact : t.remove}
          </button>
        )}
        <div className="dp-editor-footer-right">
          <button
            type="button"
            className="dp-primary-btn"
            disabled={!canSave}
            onClick={() => void handleSave()}
          >
            {primaryLabel}
          </button>
        </div>
      </div>

      <ConfirmSheet
        open={confirmRemove && Boolean(contact)}
        title={
          pending
            ? t.friends.withdrawTitle(contact?.name ?? "")
            : paired ? t.confirmUnpairTitle(contact?.name ?? "") : t.confirmRemoveContactTitle(contact?.name ?? "")
        }
        desc={pending ? t.friends.withdrawDesc : paired ? t.confirmUnpairDesc : t.confirmRemoveDesc}
        cancelLabel={t.cancel}
        confirmLabel={pending ? t.friends.withdraw : paired ? t.confirmUnpairBtn : t.remove}
        onCancel={() => setConfirmRemove(false)}
        onConfirm={() => void handleRemove()}
      />
    </div>
  );
};
