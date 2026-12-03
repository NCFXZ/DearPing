import React, { useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
import type {
  BannerToast,
  Contact,
  HistoryEntry,
  InstantPing,
  ReminderView,
} from "../types";
import { ConfirmSheet } from "./ConfirmSheet";
import { HistoryView } from "./HistoryView";
import { IconMore } from "./Icons";
import { SegmentedPill } from "./SegmentedPill";
import { ToastBanner } from "./ToastBanner";
import { useFlip, usePresence, usePresenceList } from "../utils/motion";
import { createAsyncActionRunner } from "../utils/asyncAction";

/** 「提醒与记录」二级页的两个 Tab */
export type ActivityTab = "reminders" | "history";

interface RemindersViewProps {
  reminders: ReminderView[];
  history: HistoryEntry[];
  instantPings: InstantPing[];
  contacts: Contact[];
  activeTab: ActivityTab;
  onTabChange: (tab: ActivityTab) => void;
  toast: BannerToast | null;
  onDismissToast: () => void;
  onToggleReminder: (id: string, enabled: boolean) => Promise<void>;
  onDeleteReminder: (id: string) => Promise<void>;
  onEditReminder: (id: string) => void;
  onResendPing: (historyId: string) => void;
  onDeleteHistory: (id: string) => Promise<void>;
}

export const RemindersView: React.FC<RemindersViewProps> = ({
  reminders,
  history,
  instantPings,
  contacts,
  activeTab,
  onTabChange,
  toast,
  onDismissToast,
  onToggleReminder,
  onDeleteReminder,
  onEditReminder,
  onResendPing,
  onDeleteHistory,
}) => {
  const { t, localizeNextTrigger, localizeError } = useI18n();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const actionRunner = useRef(createAsyncActionRunner()).current;
  const runAction = (action: () => Promise<void>) => {
    setError("");
    return actionRunner(action, { onBusy: setBusy, onError: failure => setError(localizeError(failure, t.actionFailed)) });
  };
  const [openMenuId, setOpenMenuId] = useState<string | null>(null);
  const menuContainerRef = useRef<HTMLDivElement | null>(null);
  // 菜单在关闭后保留一个出场动画周期再卸载
  const menu = usePresence(openMenuId);
  // 删除与记录、设备、配对一致：先二次确认（UI设计规范 §9.13）
  const [deleteId, setDeleteId] = useState<string | null>(null);
  // 确认期间该提醒已被其他设备删除时，直接收起确认
  useEffect(() => {
    if (deleteId && !reminders.some((r) => r.id === deleteId)) setDeleteId(null);
    if (openMenuId && !reminders.some(r => r.id === openMenuId)) setOpenMenuId(null);
  }, [reminders, deleteId, openMenuId]);

  // Close dropdown menu cleanly on outside click or Escape (without leaving the page)
  useEffect(() => {
    if (!openMenuId) return;
    const onMouseDown = (e: MouseEvent) => {
      if (
        menuContainerRef.current &&
        !menuContainerRef.current.contains(e.target as Node)
      ) {
        setOpenMenuId(null);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setOpenMenuId(null);
      }
    };
    document.addEventListener("mousedown", onMouseDown);
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      document.removeEventListener("mousedown", onMouseDown);
      window.removeEventListener("keydown", onKeyDown, true);
    };
  }, [openMenuId]);

  // 只放定时提醒，按「每天重复 / 仅一次」分组
  const groups = [
    {
      key: "daily",
      title: t.repeatDaily,
      items: reminders.filter((r) => r.schedule.type === "daily"),
    },
    {
      key: "once",
      title: t.repeatOnce,
      items: reminders.filter((r) => r.schedule.type === "once"),
    },
  ].filter((g) => g.items.length > 0);
  const lastGroup = groups[groups.length - 1];
  const lastId = lastGroup?.items[lastGroup.items.length - 1]?.id;
  const totalCount = groups.reduce((n, g) => n + g.items.length, 0);

  // 分组标题与卡片拍平成一列：删除时卡片原位淡出，其余卡片随后平滑补位（FLIP）
  type Row =
    | { key: string; kind: "title"; title: string }
    | { key: string; kind: "card"; rem: ReminderView };
  const rows: Row[] = groups.flatMap((g) => [
    { key: `group:${g.key}`, kind: "title" as const, title: g.title },
    ...g.items.map((rem) => ({ key: `card:${rem.id}`, kind: "card" as const, rem })),
  ]);
  const rowEntries = usePresenceList(rows, (r) => r.key);
  const listRef = useRef<HTMLDivElement | null>(null);
  useFlip(
    listRef,
    JSON.stringify(rowEntries.map((e) => [e.key, e.state === "leaving"]))
  );

  const handleSwitchTab = (next: ActivityTab) => {
    setOpenMenuId(null);
    onDismissToast();
    onTabChange(next);
  };

  const formatReminderSubline = (r: ReminderView): string => {
    const peerPart =
      r.direction === "incoming"
        ? t.fromPeer(r.sender_name)
        : t.toPeer(r.target_name);
    if (!r.enabled) {
      return `${peerPart} · ${t.pausedLabel}`;
    }
    const nextLabel = localizeNextTrigger(r.next_trigger_label);
    if (nextLabel) {
      return `${peerPart} · ${t.nextTriggerPrefix(nextLabel)}`;
    }
    return `${peerPart} · ${t.triggeredLabel}`;
  };

  return (
    <div className="dp-reminders-view dp-view-enter">
      <SegmentedPill
        className="dp-segment-2"
        value={activeTab}
        onChange={handleSwitchTab}
        options={[
          { value: "reminders", label: t.tabReminders },
          { value: "history", label: t.tabHistory },
        ]}
      />

      <ToastBanner toast={toast} onDismiss={onDismissToast} />
      {error && <div className="dp-error-msg" role="alert">{error}</div>}

      {activeTab === "history" ? (
        <HistoryView
          key="history"
          history={history}
          instantPings={instantPings}
          contacts={contacts}
          onResendPing={onResendPing}
          onDeleteHistory={onDeleteHistory}
        />
      ) : (
        <div
          key="reminders"
          className={`dp-card-list dp-panel-fade ${menu.item ? "has-open-menu" : ""}`}
          ref={(el) => {
            menuContainerRef.current = el;
            listRef.current = el;
          }}
        >
          {rowEntries.length === 0 ? (
            <div className="dp-empty-state dp-panel-fade">{t.emptyReminders}</div>
          ) : (
            rowEntries.map(({ key, item: row, state }) => {
              const motionClass =
                state === "entering" ? " dp-item-pop" : state === "leaving" ? " is-leaving" : "";
              if (row.kind === "title") {
                return (
                  <div key={key} data-flip={key} className={`dp-list-group-title${motionClass}`}>
                    {row.title}
                  </div>
                );
              }
              const rem = row.rem;
              const leaving = state === "leaving";
              const editable = rem.direction !== "incoming";
              const flipUp = totalCount >= 2 && rem.id === lastId;
              return (
                <div
                  key={key}
                  data-flip={key}
                  aria-hidden={leaving || undefined}
                  className={`dp-reminder-card ${!rem.enabled ? "paused" : ""} ${
                    menu.item === rem.id ? "menu-open" : ""
                  } ${editable ? "is-clickable" : ""}${motionClass}`}
                  onClick={editable && !leaving && !busy ? () => onEditReminder(rem.id) : undefined}
                >
                  <div className="dp-reminder-info">
                    <div className="dp-reminder-title">{rem.title}</div>
                    <div className="dp-reminder-sub">
                      {formatReminderSubline(rem)}
                    </div>
                    {rem.schedule.type === "daily" &&
                      rem.schedule.times.length > 0 && (
                        <div className="dp-reminder-time-chips">
                          {rem.schedule.times.map((tm) => (
                            <span key={tm} className="dp-mini-time-chip">
                              {tm}
                            </span>
                          ))}
                        </div>
                      )}
                  </div>
                  <div
                    className="dp-card-menu-anchor"
                    onClick={(e) => e.stopPropagation()}
                  >
                    <button
                      type="button"
                      className="dp-icon-ghost-btn"
                      disabled={busy || leaving}
                      onClick={() =>
                        setOpenMenuId((cur) => (cur === rem.id ? null : rem.id))
                      }
                      aria-label={`${t.moreActionsAria} · ${rem.title}`}
                      aria-haspopup="menu"
                      aria-expanded={openMenuId === rem.id}
                    >
                      <IconMore size={16} />
                    </button>
                    {menu.item === rem.id && (
                      <div
                        role="menu"
                        aria-label={t.moreActionsAria}
                        className={`dp-dropdown-menu ${flipUp ? "flip-up" : ""} ${
                          menu.closing ? "is-closing" : ""
                        }`}
                      >
                        {editable && (
                          <button
                            type="button"
                            role="menuitem"
                            disabled={busy || leaving || menu.closing}
                            onClick={() => {
                              setOpenMenuId(null);
                              onEditReminder(rem.id);
                            }}
                          >
                            {t.edit}
                          </button>
                        )}
                        <button
                          type="button"
                          role="menuitem"
                          disabled={busy || leaving || menu.closing}
                          onClick={() => {
                            setOpenMenuId(null);
                            void runAction(() => onToggleReminder(rem.id, !rem.enabled));
                          }}
                        >
                          {rem.enabled ? t.menuPause : t.menuResume}
                        </button>
                        <button
                          type="button"
                          role="menuitem"
                          className="danger"
                          disabled={busy || leaving || menu.closing}
                          onClick={() => {
                            setOpenMenuId(null);
                            setDeleteId(rem.id);
                          }}
                        >
                          {t.menuDelete}
                        </button>
                      </div>
                    )}
                  </div>
                </div>
              );
            })
          )}
        </div>
      )}

      <ConfirmSheet
        open={deleteId !== null}
        title={t.reminderDeleteTitle}
        desc={t.reminderDeleteDesc}
        cancelLabel={t.cancel}
        confirmLabel={t.reminderDeleteConfirm}
        onCancel={() => setDeleteId(null)}
        onConfirm={() => {
          const id = deleteId;
          setDeleteId(null);
          if (id) void runAction(() => onDeleteReminder(id));
        }}
      />
    </div>
  );
};
