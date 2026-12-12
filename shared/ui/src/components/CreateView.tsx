import React, { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useI18n } from "../i18n";
import type { BannerToast, Contact, InstantPing, PatchReminderInput, ReminderView, ScheduleRule } from "../types";
import { dismissRecentMessage, parseRecentDismissals, recentSentMessages } from "../utils/recentMessages";
import { isResendRecipientAvailable, type ReplyDraft, type ResendDraft } from "../utils/historyActions";
import { isContactPaired } from "../utils/contactState";
import { isComposingKey } from "../utils/keyboard";
import { defaultOnceDateTime, nextDailyTime, onceTimeHasPassed } from "../utils/scheduleDefaults";
import { CharacterAvatar } from "./Avatars";
import { Collapse } from "./Collapse";
import { DateCardInput } from "./DateCardInput";
import {
  IconCheck,
  IconCheckCircle,
  IconClose,
  IconMinusCircle,
  IconMoon,
  IconPlus,
  IconReply,
} from "./Icons";
import {
  MOTION,
  prefersReducedMotion,
  useFlip,
  usePresence,
  usePresenceList,
  type PresenceEntry,
} from "../utils/motion";
import { SegmentedPill } from "./SegmentedPill";
import { SelectDropdown } from "./SelectDropdown";
import { TimeCardInput } from "./TimeCardInput";

/** 「什么时候」：现在＝立即发送；每天 / 某天＝定时提醒 */
export type SendWhen = "now" | "daily" | "once";

interface CreateViewProps {
  active?: boolean;
  contacts: Contact[];
  recipientTokens?: Record<string, string>;
  instantPings: InstantPing[];
  dndEnabled?: boolean;
  timezoneLabel: string;
  /** 编辑模式：预填该提醒，只允许「每天 / 某天」，保存后由外层返回 */
  editing?: ReminderView | null;
  /** 历史再次发送只回填，必须由用户在发送页确认。 */
  draft?: ResendDraft;
  /** 历史收到消息「回复」带入的上下文：切回发送页「现在」模式并选中对方。 */
  reply?: ReplyDraft;
  onCreateReminder: (
    title: string,
    targetContactId: string,
    schedule: ScheduleRule,
    expectedRecipient?: string,
  ) => Promise<BannerToast | null>;
  onSendInstant: (
    content: string,
    targetContactId: string,
    reply?: ReplyDraft,
    expectedRecipient?: string,
  ) => Promise<BannerToast | null>;
  onUpdateReminder?: (input: PatchReminderInput, isCurrentDraft: () => boolean, expectedRecipient?: string) => Promise<void>;
  /** 打开某个对象的编辑页（去配对） */
  onOpenContact: (contactId: string) => void;
  /** 打开「我们 › 伴侣与亲友」 */
  onOpenPeople: () => void;
  onDirtyChange?: (dirty: boolean) => void;
}

interface TimeSlotItem {
  key: number;
  time: string;
}

const LAST_TARGET_KEY = "dearping.send.lastTarget";
const LAST_WHEN_KEY = "dearping.send.lastWhen";
const DISMISSED_RECENT_KEY = "dearping.send.dismissedRecent";
const MANAGE_VALUE = "__manage__";
/** 发送 / 保存后的原地反馈：底栏状态停留时长与按钮「已发送 ✓」时长 */
const STATUS_MS = 5200;
const DONE_FLASH_MS = 1600;

function readStored(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeStored(key: string, value: string) {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    /* 隐私模式等不可写时忽略 */
  }
}

/** 默认对象：上次使用 → 第一个非自己的对象 → 列表第一个 */
function pickDefaultTarget(contacts: Contact[]): string {
  const last = readStored(LAST_TARGET_KEY);
  if (last && contacts.some((c) => c.id === last)) return last;
  return (contacts.find((c) => !c.is_self) ?? contacts[0])?.id ?? "self";
}

function pickDefaultWhen(): SendWhen {
  const last = readStored(LAST_WHEN_KEY);
  return last === "daily" || last === "once" ? last : "now";
}

interface FormSnapshot {
  content: string;
  targetId: string;
  when: SendWhen;
  slots: TimeSlotItem[];
  onceDate: string;
  onceTime: string;
}

function buildInitial(
  editing: ReminderView | null | undefined,
  contacts: Contact[],
  draft?: ResendDraft,
  reply?: ReplyDraft,
): FormSnapshot {
  const once = defaultOnceDateTime();
  if (editing) {
    const s = editing.schedule;
    return {
      content: editing.title,
      targetId: editing.target_contact_id,
      when: s.type,
      slots:
        s.type === "daily" && s.times.length > 0
          ? s.times.map((time, i) => ({ key: i + 1, time }))
          : [{ key: 1, time: "11:00" }],
      onceDate: s.type === "once" ? s.date : once.date,
      onceTime: s.type === "once" ? s.time : once.time,
    };
  }
  return {
    content: draft?.content ?? "",
    targetId: reply?.targetContactId ?? draft?.targetContactId ?? pickDefaultTarget(contacts),
    when: reply || draft ? "now" : pickDefaultWhen(),
    slots: [{ key: 1, time: "11:00" }],
    onceDate: once.date,
    onceTime: once.time,
  };
}

function scheduleKey(schedule: ScheduleRule): string {
  return schedule.type === "daily"
    ? JSON.stringify([schedule.type, ...Array.from(new Set(schedule.times)).sort()])
    : JSON.stringify([schedule.type, schedule.date, schedule.time]);
}

export const CreateView: React.FC<CreateViewProps> = ({
  active = true,
  contacts,
  recipientTokens,
  instantPings,
  dndEnabled = false,
  timezoneLabel,
  editing = null,
  draft,
  reply,
  onCreateReminder,
  onSendInstant,
  onUpdateReminder,
  onOpenContact,
  onOpenPeople,
  onDirtyChange,
}) => {
  const { t, localizeTimezone, localizeError } = useI18n();
  const [dismissedRecent, setDismissedRecent] = useState(() => parseRecentDismissals(readStored(DISMISSED_RECENT_KEY)));
  const recentMessages = useMemo(() => recentSentMessages(instantPings, dismissedRecent), [instantPings, dismissedRecent]);
  const recentEntries = usePresenceList(recentMessages, (m) => m);
  const isEdit = Boolean(editing);
  const bodyRef = useRef<HTMLDivElement>(null);
  // 胶囊增删 / 换行时，剩余胶囊与下方各行平滑移位（FLIP）
  useFlip(
    bodyRef,
    isEdit
      ? ""
      : JSON.stringify(recentEntries.map((e) => [e.key, e.state === "leaving"]))
  );
  // 挂载后才出现的「最近发送」行需要展开动画；进入页面时已有的行随视图一起入场
  const mountedRef = useRef(false);
  useEffect(() => {
    mountedRef.current = true;
  }, []);
  const removeRecent = (phrase: string) => {
    const next = dismissRecentMessage(instantPings, phrase, dismissedRecent);
    setDismissedRecent(next);
    writeStored(DISMISSED_RECENT_KEY, JSON.stringify(next));
  };
  const [draftActive, setDraftActive] = useState(Boolean(draft || reply));
  const [replyDraft, setReplyDraft] = useState<ReplyDraft | null>(reply ?? null);
  const replyContextPresence = usePresence(replyDraft);
  const [initial] = useState(() => buildInitial(editing, contacts, draft, reply));

  const [contentDraft, setContent] = useState<string | null>(editing ? null : initial.content);
  const content = contentDraft ?? editing?.title ?? initial.content;
  const [targetId, setTargetId] = useState(initial.targetId);
  const [targetToken, setTargetToken] = useState(recipientTokens?.[initial.targetId]);
  const [confirmedTarget, setConfirmedTarget] = useState(editing?.target_contact_id);
  const [when, setWhen] = useState<SendWhen>(initial.when);
  const nextSlotKey = useRef(initial.slots.length + 1);
  const addedSlotKeysRef = useRef<Set<number>>(new Set());
  const animateWhenPanelRef = useRef(false);
  const [dailySlots, setDailySlots] = useState<TimeSlotItem[]>(initial.slots);
  const [removingKeys, setRemovingKeys] = useState<number[]>([]);
  const [onceDate, setOnceDate] = useState(initial.onceDate);
  const [onceTime, setOnceTime] = useState(initial.onceTime);
  const [onceTimeChosen, setOnceTimeChosen] = useState(false);
  const autoOnce = !onceTimeChosen && editing?.schedule.type !== "once";
  const syncedSchedule = editing ? scheduleKey(editing.schedule) : null;
  const [scheduleBaseline, setScheduleBaseline] = useState(syncedSchedule);
  const [submitting, setSubmitting] = useState(false);
  const [errorText, setErrorText] = useState<string | null>(null);
  const [status, setStatus] = useState<BannerToast | null>(null);
  const [statusSeq, setStatusSeq] = useState(0);
  const statusPresence = usePresence(status);
  const [doneKind, setDoneKind] = useState<"now" | "saved" | null>(null);
  const draftRevision = useRef(0);

  const inputRef = useRef<HTMLInputElement>(null);
  const timeListRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (reply) {
      const raf = requestAnimationFrame(() => inputRef.current?.focus());
      return () => cancelAnimationFrame(raf);
    }
  }, [reply]);

  const markDraftChanged = () => {
    draftRevision.current++;
    setDoneKind((prev) => (prev !== null ? null : prev));
  };

  // 底栏状态与「已发送 ✓」自动消失
  useEffect(() => {
    if (!status) return;
    const timer = window.setTimeout(() => setStatus(null), STATUS_MS);
    return () => window.clearTimeout(timer);
  }, [status]);
  useEffect(() => {
    if (!doneKind) return;
    const timer = window.setTimeout(() => setDoneKind(null), DONE_FLASH_MS);
    return () => window.clearTimeout(timer);
  }, [doneKind]);

  const activeSlots = dailySlots.filter((s) => !removingKeys.includes(s.key));
  const schedule: ScheduleRule = when === "daily"
    ? { type: "daily", times: activeSlots.map(slot => slot.time) }
    : { type: "once", date: onceDate, time: onceTime };
  const scheduleChanged = isEdit && scheduleKey(schedule) !== scheduleBaseline;

  // Adopt synced fields the user hasn't edited. Only locally changed fields are
  // written back, so a title edit cannot undo a newer schedule.
  useLayoutEffect(() => {
    if (!editing || scheduleBaseline === syncedSchedule) return;
    if (!scheduleChanged) {
      setWhen(editing.schedule.type);
      if (editing.schedule.type === "daily") {
        setDailySlots(editing.schedule.times.map(time => ({ key: nextSlotKey.current++, time })));
        setRemovingKeys([]);
      } else {
        setOnceDate(editing.schedule.date);
        setOnceTime(editing.schedule.time);
      }
    }
    setScheduleBaseline(syncedSchedule);
  }, [editing, scheduleBaseline, scheduleChanged, syncedSchedule]);

  // 编辑模式：上报是否有未保存修改（由顶栏返回 / Esc 做二次确认）
  const titleChanged = Boolean(editing && content.trim() !== editing.title);
  const targetChanged = Boolean(editing && targetId !== editing.target_contact_id);
  const targetNeedsConfirmation = Boolean(editing && confirmedTarget !== editing.target_contact_id);
  const dirty = titleChanged || scheduleChanged ||
    (targetChanged && (!targetNeedsConfirmation || targetId !== initial.targetId));
  useEffect(() => {
    onDirtyChange?.(dirty);
  }, [dirty, onDirtyChange]);

  const targetReassigned = recipientTokens?.[targetId] !== targetToken;
  const selectedContact = targetReassigned ? undefined : contacts.find((c) => c.id === targetId);

  const recipientError = !selectedContact || (draftActive && !isResendRecipientAvailable(selectedContact))
    ? t.historyRecipientUnavailable
    : targetNeedsConfirmation
    ? localizeError("reminder_recipient_changed", t.historyRecipientUnavailable)
    : null;
  const needsPairingHint =
    selectedContact &&
    !selectedContact.is_self &&
    !isContactPaired(selectedContact);
  const pairingHint = usePresence(needsPairingHint ? selectedContact : null);

  const canSubmit = content.trim().length > 0 && !submitting && !recipientError;

  const targetOptions = useMemo(() => {
    const options = contacts.map((c) => {
      const isDnd = c.remote_dnd_enabled || (c.is_self && dndEnabled);
      const relation = t.relations[c.relation];
      const label = c.is_self && c.name === "我" ? t.relations.self_user : c.name;
      const baseTitle = c.is_self
        ? t.selfTooltip
        : c.pending_request
        ? `${c.name} · ${t.friends.waiting}`
        : isContactPaired(c)
        ? t.pairedTooltip(c.name)
        : t.unpairedTooltip(c.name);
      return {
        value: c.id,
        label,
        leading: (
          <span className="dp-select-avatar">
            <CharacterAvatar
              avatarId={c.avatar_id}
              customAvatarUrl={c.custom_avatar_url}
              size={18}
            />
          </span>
        ),
        trailing: isDnd ? (
          <IconMoon size={12} className="dp-dnd-moon" />
        ) : undefined,
        badge: c.is_self && label === relation ? undefined : relation,
        title: isDnd ? `${baseTitle}${t.dndSuffix}` : baseTitle,
      };
    });
    if (isEdit) return options;
    return [
      ...options,
      {
        value: MANAGE_VALUE,
        label: t.manageContacts,
        leading: (
          <span className="dp-select-avatar dp-select-manage">
            <IconPlus size={12} />
          </span>
        ),
        trailing: undefined,
        badge: undefined,
        title: t.manageContacts,
      },
    ];
  }, [contacts, dndEnabled, isEdit, t]);

  const handleTargetChange = (value: string) => {
    if (value === MANAGE_VALUE) {
      onOpenPeople();
      return;
    }
    if (!contacts.some(contact => contact.id === value)) return;
    setTargetId(value);
    const token = recipientTokens?.[value];
    setTargetToken(token);
    setConfirmedTarget(editing?.target_contact_id);
    if (replyDraft && (value !== replyDraft.targetContactId || token !== targetToken)) {
      setReplyDraft(null);
      setDraftActive(false);
    }
    setErrorText(null);
    markDraftChanged();
  };

  const handleContentChange = (value: string) => {
    setContent(value === editing?.title ? null : value);
    markDraftChanged();
  };

  // Leave explicitly selected times alone, including an existing reminder's time.
  const refreshOnceDefault = () => {
    const next = defaultOnceDateTime();
    setOnceDate(next.date);
    setOnceTime(next.time);
  };
  useEffect(() => {
    if (!active || when !== "once" || !autoOnce) return;
    let timer: number;
    const refreshExpiredTime = () => {
      window.clearTimeout(timer);
      if (onceTimeHasPassed(onceDate, onceTime)) {
        refreshOnceDefault();
      } else {
        timer = window.setTimeout(refreshExpiredTime, 60_000 - Date.now() % 60_000);
      }
    };
    refreshExpiredTime();
    window.addEventListener("focus", refreshExpiredTime);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("focus", refreshExpiredTime);
    };
  }, [active, when, autoOnce, onceDate, onceTime]);

  const handleWhenChange = (next: SendWhen) => {
    if (next === "once" && when !== "once" && autoOnce) refreshOnceDefault();
    if (next !== when) {
      animateWhenPanelRef.current = true;
      addedSlotKeysRef.current.clear();
    }
    if (next !== "now" && replyDraft) {
      setReplyDraft(null);
      setDraftActive(false);
    }
    setWhen(next);
    markDraftChanged();
  };

  const handleOnceDateChange = (next: string) => {
    setOnceTimeChosen(true);
    setOnceDate(next);
    markDraftChanged();
  };

  const handleOnceTimeChange = (next: string) => {
    setOnceTimeChosen(true);
    setOnceTime(next);
    markDraftChanged();
  };

  const suggestedTime = schedule.type === "daily" ? nextDailyTime(schedule.times) : null;
  const revealLastTime = () => {
    const list = timeListRef.current;
    list?.scrollTo({ top: list.scrollHeight, behavior: prefersReducedMotion() ? "auto" : "smooth" });
  };
  const handleAddTime = () => {
    if (suggestedTime === null) return;
    markDraftChanged();
    const key = nextSlotKey.current++;
    addedSlotKeysRef.current.add(key);
    setDailySlots((prev) => [...prev, { key, time: suggestedTime }]);
    requestAnimationFrame(revealLastTime);
  };

  const handleUpdateTime = (key: number, value: string) => {
    markDraftChanged();
    setDailySlots((prev) =>
      prev.map((slot) => (slot.key === key ? { ...slot, time: value } : slot))
    );
  };

  const handleRemoveTime = (key: number) => {
    if (activeSlots.length <= 1 || removingKeys.includes(key)) return;
    markDraftChanged();
    if (prefersReducedMotion()) {
      addedSlotKeysRef.current.delete(key);
      setDailySlots((prev) => prev.filter((slot) => slot.key !== key));
      return;
    }
    // 先播放折叠退出动画，再从列表移除（时长与 --dur-exit 一致）
    setRemovingKeys((prev) => [...prev, key]);
    window.setTimeout(() => {
      addedSlotKeysRef.current.delete(key);
      setDailySlots((prev) => prev.filter((slot) => slot.key !== key));
      setRemovingKeys((prev) => prev.filter((k) => k !== key));
    }, MOTION.exit);
  };

  const handleSubmit = async () => {
    const trimmed = content.trim();
    if (!trimmed || submitting || doneKind !== null) return;
    if (recipientError) { setErrorText(recipientError); return; }
    setErrorText(null);
    setSubmitting(true);
    const submittedRevision = draftRevision.current;
    try {
      if (editing) {
        await onUpdateReminder?.(
          {
            id: editing.id,
            expected_target_contact_id: editing.target_contact_id,
            ...(titleChanged ? { title: trimmed } : {}),
            ...(targetChanged ? { target_contact_id: targetId } : {}),
            ...(scheduleChanged ? { schedule } : {}),
          },
          () => submittedRevision === draftRevision.current,
          targetToken,
        );
        return;
      }
      const submittedWhen = when;
      const result =
        submittedWhen === "now"
          ? await onSendInstant(trimmed, targetId, replyDraft ?? undefined, targetToken)
          : await onCreateReminder(trimmed, targetId, schedule, targetToken);
      writeStored(LAST_TARGET_KEY, targetId);
      writeStored(LAST_WHEN_KEY, submittedWhen);
      // A slow send must leave any newer draft ready for the next submission.
      if (submittedRevision === draftRevision.current) {
        setContent("");
        setDraftActive(false);
        setReplyDraft(null);
        setDoneKind(submittedWhen === "now" && !result?.actionContactId ? "now" : "saved");
      }
      setStatus(result);
      if (result) setStatusSeq((n) => n + 1);
    } catch (err) {
      setErrorText(localizeError(err, t.actionFailed));
    } finally {
      setSubmitting(false);
    }
  };

  const whenOptions = isEdit
    ? [
        { value: "daily" as const, label: t.whenDaily },
        { value: "once" as const, label: t.whenOnce },
      ]
    : [
        { value: "now" as const, label: t.whenNow },
        { value: "daily" as const, label: t.whenDaily },
        { value: "once" as const, label: t.whenOnce },
      ];

  const primaryLabel = submitting
    ? t.processing
    : isEdit
    ? t.saveChanges
    : when === "now"
    ? t.sendNow
    : t.saveReminder;

  // Keep a pending send and its original recipient binding across navigation,
  // while unmounting all controls, keyboard listeners and portalled menus.
  if (!active) return null;

  const singleDailySlot = activeSlots.length <= 1;

  return (
    <div className="dp-create-view">
      <div ref={bodyRef} className="dp-create-body">
        <div className="dp-form-rows">
          <div className="dp-form-row">
            <span className="dp-row-label">{t.labelTarget}</span>
            <SelectDropdown
              size="md"
              ariaLabel={t.labelTarget}
              value={targetReassigned ? "" : targetId}
              unavailableLabel={t.historyRecipientUnavailable}
              onChange={handleTargetChange}
              options={targetOptions}
            />
          </div>

          {pairingHint.item && (
            <Collapse
              className="dp-hint-collapse"
              closing={pairingHint.closing}
              animateIn={mountedRef.current}
            >
              <div className="dp-inline-hint">
                {pairingHint.item.pending_request ? <span>{t.friends.waiting}</span> : <>
                <span>{t.unpairedHintPrefix(pairingHint.item.name)}</span>
                <a
                  href="#"
                  className="dp-link-btn"
                  onClick={(event) => {
                    event.preventDefault();
                    onOpenContact(pairingHint.item!.id);
                  }}
                >
                  {t.unpairedHintAction}
                </a>
                </>}
              </div>
            </Collapse>
          )}

          {replyContextPresence.item && (
            <Collapse
              className="dp-reply-collapse"
              closing={replyContextPresence.closing}
              animateIn={mountedRef.current}
            >
              <div className="dp-form-row dp-reply-row">
                <span className="dp-row-label">{t.replyLabel}</span>
                <div
                  className="dp-reply-context-pill"
                  title={replyContextPresence.item.replyToMessage}
                >
                  <IconReply size={12} className="dp-reply-context-icon" />
                  <span className="dp-reply-context-text">
                    {replyContextPresence.item.replyToMessage}
                  </span>
                  <button
                    type="button"
                    className="dp-reply-context-close"
                    aria-label={t.cancelReplyAria}
                    title={t.cancelReplyAria}
                    onClick={() => {
                      setReplyDraft(null);
                      setDraftActive(false);
                      markDraftChanged();
                    }}
                  >
                    <IconClose size={12} />
                  </button>
                </div>
              </div>
            </Collapse>
          )}

          <div className="dp-form-row">
            <label className="dp-row-label" htmlFor="dp-content-input">
              {t.labelContent}
            </label>
            <input
              ref={inputRef}
              id="dp-content-input"
              className="dp-text-input"
              type="text"
              value={content}
              onChange={(e) => handleContentChange(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !isComposingKey(e.nativeEvent) && canSubmit && doneKind === null) {
                  void handleSubmit();
                }
              }}
              placeholder={
                when === "now" ? t.placeholderInstant : t.placeholderScheduled
              }
              maxLength={80}
            />
          </div>

          {!isEdit && recentEntries.length > 0 && (
            <RecentMessagesRow
              entries={recentEntries}
              animateIn={mountedRef.current}
              content={content}
              title={t.recentSentTitle}
              removeLabel={t.removeRecentMessage}
              onPick={(phrase) => {
                handleContentChange(phrase);
                inputRef.current?.focus();
              }}
              onRemove={removeRecent}
            />
          )}

          <div className="dp-form-row" data-flip="when-row">
            <span className="dp-row-label">{t.labelWhen}</span>
            <SegmentedPill ariaLabel={t.labelWhen} value={when} onChange={handleWhenChange} options={whenOptions} />
          </div>
        </div>

        {when === "daily" && (
          <div
            className={`dp-time-section${animateWhenPanelRef.current ? " dp-panel-fade" : ""}`}
            key="daily-panel"
            data-flip="panel"
          >
            <div className="dp-time-section-header">
              <div className="dp-time-section-title">
                <span>{t.dailyTimesTitle}</span>
                <span className="dp-tz-label">
                  {localizeTimezone(timezoneLabel)}
                </span>
              </div>
              <button
                type="button"
                className="dp-text-btn dp-text-btn-trailing"
                onClick={handleAddTime}
                disabled={suggestedTime === null}
              >
                <IconPlus size={14} />
                <span>{t.addTime}</span>
              </button>
            </div>

            <div
              ref={timeListRef}
              className="dp-time-list"
              onTransitionEnd={event => {
                // The first frame can still measure the new rows at zero height.
                const last = event.currentTarget.lastElementChild;
                if (event.propertyName === "grid-template-rows" && last === event.target
                    && !last.classList.contains("is-closing")) revealLastTime();
              }}
            >
              {dailySlots.map((slot) => {
                const isAdded = addedSlotKeysRef.current.has(slot.key);
                return (
                  <Collapse
                    key={slot.key}
                    animateIn={isAdded}
                    closing={removingKeys.includes(slot.key)}
                  >
                    <div
                      className={`dp-time-row${isAdded ? " dp-item-pop" : ""}${
                        singleDailySlot ? " is-single" : ""
                      }`}
                    >
                      <TimeCardInput
                        value={slot.time}
                        onChange={(val) => handleUpdateTime(slot.key, val)}
                        caption={null}
                      />
                      <button
                        type="button"
                        className="dp-remove-time-btn"
                        disabled={singleDailySlot}
                        aria-hidden={singleDailySlot || undefined}
                        tabIndex={singleDailySlot ? -1 : undefined}
                        onClick={() => handleRemoveTime(slot.key)}
                        aria-label={t.removeTimeTooltip}
                        title={
                          singleDailySlot
                            ? t.removeTimeKeepOne
                            : t.removeTimeTooltip
                        }
                      >
                        <IconMinusCircle size={18} />
                      </button>
                    </div>
                  </Collapse>
                );
              })}
            </div>
          </div>
        )}

        {when === "once" && (
          <div
            className={`dp-once-grid${animateWhenPanelRef.current ? " dp-panel-fade" : ""}`}
            key="once-panel"
            data-flip="panel"
          >
            <DateCardInput value={onceDate} onChange={handleOnceDateChange} />
            <TimeCardInput value={onceTime} onChange={handleOnceTimeChange} />
          </div>
        )}

        {(errorText || recipientError) && <div className="dp-error-msg" role="alert">{errorText ?? recipientError}</div>}
      </div>

      <div className="dp-create-footer">
        {statusPresence.item && (
          <div
            key={statusSeq}
            className={`dp-send-status ${statusPresence.closing ? "is-closing" : ""}`}
            role="status"
          >
            <IconCheckCircle size={20} className="dp-send-status-icon" />
            <div className="dp-send-status-text">
              <div className="dp-send-status-title">
                {statusPresence.item.title}
              </div>
              {/* 未配对：上方行内提示已说明并可直接去配对，这里只保留结果标题 */}
              {statusPresence.item.subtitle && !statusPresence.item.actionContactId && (
                <div className="dp-send-status-sub">
                  <span className="dp-send-status-sub-text">
                    {statusPresence.item.subtitle}
                  </span>
                </div>
              )}
            </div>
          </div>
        )}
        <button
          type="button"
          className={`dp-primary-btn ${doneKind ? "is-done" : ""}`}
          disabled={!canSubmit && doneKind === null}
          aria-disabled={doneKind !== null || !canSubmit || undefined}
          aria-live="polite"
          onClick={() => {
            if (doneKind !== null) return;
            void handleSubmit();
          }}
        >
          {doneKind ? (
            <>
              <IconCheck size={14} className="dp-icon-pop" />
              <span>{doneKind === "now" ? t.sentDone : t.savedDone}</span>
            </>
          ) : (
            primaryLabel
          )}
        </button>
      </div>
    </div>
  );
};

interface RecentMessagesRowProps {
  entries: PresenceEntry<string>[];
  /** 行在页面挂载之后才出现（首次发送 / 再次出现）时，播放展开动画 */
  animateIn: boolean;
  content: string;
  title: string;
  removeLabel: (message: string) => string;
  onPick: (message: string) => void;
  onRemove: (message: string) => void;
}

/**
 * 「最近发送」行：整行出现 / 全部移除时高度折叠展开（§10.2 提示出现 / 删除条目），
 * 单个胶囊弹入、缩放淡出，其余胶囊由外层 FLIP 平滑补位。
 */
const RecentMessagesRow: React.FC<RecentMessagesRowProps> = ({
  entries,
  animateIn,
  content,
  title,
  removeLabel,
  onPick,
  onRemove,
}) => {
  const closing = entries.every((e) => e.state === "leaving");

  return (
    <Collapse className="dp-recent-collapse" closing={closing} animateIn={animateIn}>
      <div className="dp-form-row dp-recent-messages-row">
        <span className="dp-row-label">{title}</span>
        <div className="dp-phrase-row" role="group" aria-label={title}>
          {entries.map(({ key: phrase, state }) => {
            const leaving = state === "leaving";
            return (
              <span
                key={phrase}
                data-flip={`recent:${phrase}`}
                aria-hidden={leaving || undefined}
                className={`dp-phrase-capsule dp-recent-message${
                  state === "entering" ? " dp-item-pop" : ""
                }${leaving ? " is-leaving" : ""}${content === phrase ? " active" : ""}`}
              >
                <button
                  type="button"
                  className="dp-recent-message-fill"
                  title={phrase}
                  aria-label={phrase}
                  tabIndex={leaving ? -1 : undefined}
                  onClick={() => onPick(phrase)}
                >
                  {phrase}
                </button>
                <button
                  type="button"
                  className="dp-recent-message-remove"
                  title={removeLabel(phrase)}
                  aria-label={removeLabel(phrase)}
                  tabIndex={leaving ? -1 : undefined}
                  onClick={() => onRemove(phrase)}
                >
                  <IconClose size={12} />
                </button>
              </span>
            );
          })}
        </div>
      </div>
    </Collapse>
  );
};
