import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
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
import { OVERLAY_ROOT_ID, OverlayPortal } from "./OverlayPortal";
import { SegmentedPill } from "./SegmentedPill";
import { ToastBanner } from "./ToastBanner";
import { useFlip, usePresence, usePresenceList } from "../utils/motion";
import { reminderState } from "../utils/reminderState";
import { createAsyncActionRunner } from "../utils/asyncAction";

/** 「提醒与记录」二级页的两个 Tab */
export type ActivityTab = "reminders" | "history";

interface CardMenuPlacement {
  top?: number;
  bottom?: number;
  right: number;
  flipUp: boolean;
}

const CARD_MENU_EST_HEIGHT = 120;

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
  onReplyHistory: (historyId: string) => void;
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
  onReplyHistory,
  onDeleteHistory,
}) => {
  const { t, localizeNextTrigger, localizeError, formatEpochShort } = useI18n();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const actionRunner = useRef(createAsyncActionRunner()).current;
  const runAction = (action: () => Promise<void>) => {
    setError("");
    return actionRunner(action, { onBusy: setBusy, onError: failure => setError(localizeError(failure, t.actionFailed)) });
  };
  const [openMenuId, setOpenMenuId] = useState<string | null>(null);
  const [menuPlacement, setMenuPlacement] = useState<CardMenuPlacement | null>(null);
  const prevTabRef = useRef<ActivityTab>(activeTab);
  const [tabDir, setTabDir] = useState<-1 | 0 | 1>(0);
  const portalMenuRef = useRef<HTMLDivElement | null>(null);
  const triggerRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const focusedMenuIdRef = useRef<string | null>(null);
  // 菜单在关闭后保留一个出场动画周期再卸载
  const menu = usePresence(openMenuId);
  // 删除与记录、设备、配对一致：先二次确认（UI设计规范 §9.13）
  const [deleteId, setDeleteId] = useState<string | null>(null);
  // 确认期间该提醒已被其他设备删除时，直接收起确认
  useEffect(() => {
    if (deleteId && !reminders.some((r) => r.id === deleteId)) setDeleteId(null);
    if (openMenuId && !reminders.some(r => r.id === openMenuId)) setOpenMenuId(null);
  }, [reminders, deleteId, openMenuId]);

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

  useLayoutEffect(() => {
    if (!openMenuId) return;
    const trigger = triggerRefs.current.get(openMenuId);
    const overlayRoot = document.getElementById(OVERLAY_ROOT_ID);
    if (!trigger || !overlayRoot) return;

    const tr = trigger.getBoundingClientRect();
    const or = overlayRoot.getBoundingClientRect();
    const spaceBelow = or.bottom - tr.bottom - 12;
    const spaceAbove = tr.top - or.top - 12;
    const flipUp = spaceBelow < CARD_MENU_EST_HEIGHT && spaceAbove > spaceBelow;
    const rawRight = or.right - tr.right;
    const right = Math.max(12, Math.min(rawRight, or.width - 140));

    if (flipUp) {
      setMenuPlacement({
        bottom: or.bottom - tr.top + 4,
        right,
        flipUp: true,
      });
    } else {
      setMenuPlacement({
        top: tr.bottom - or.top + 4,
        right,
        flipUp: false,
      });
    }
  }, [openMenuId]);

  const getEnabledMenuItems = (): HTMLButtonElement[] => {
    const el = portalMenuRef.current;
    if (!el) return [];
    return Array.from(
      el.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not(:disabled)')
    );
  };

  useEffect(() => {
    if (!openMenuId) {
      focusedMenuIdRef.current = null;
      return;
    }
    if (!menuPlacement || focusedMenuIdRef.current === openMenuId) return;
    const items = getEnabledMenuItems();
    if (items.length > 0) {
      focusedMenuIdRef.current = openMenuId;
      items[0].focus();
    } else if (portalMenuRef.current) {
      focusedMenuIdRef.current = openMenuId;
      portalMenuRef.current.focus();
    }
  }, [openMenuId, menuPlacement]);

  // Close dropdown menu cleanly on outside pointerdown, scroll, resize, or keyboard navigation
  useEffect(() => {
    if (!openMenuId) return;
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as Node;
      const trigger = triggerRefs.current.get(openMenuId);
      if (portalMenuRef.current?.contains(target) || trigger?.contains(target)) {
        return;
      }
      setOpenMenuId(null);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" || e.key === "Tab") {
        e.preventDefault();
        e.stopPropagation();
        const trigger = triggerRefs.current.get(openMenuId);
        setOpenMenuId(null);
        trigger?.focus();
        return;
      }
      if (
        e.key === "ArrowDown" ||
        e.key === "ArrowUp" ||
        e.key === "Home" ||
        e.key === "End"
      ) {
        const items = getEnabledMenuItems();
        if (items.length === 0) return;
        e.preventDefault();
        e.stopPropagation();
        const currentIndex = items.indexOf(
          document.activeElement as HTMLButtonElement
        );
        let nextIndex = 0;
        if (e.key === "ArrowDown") {
          nextIndex = currentIndex < 0 ? 0 : (currentIndex + 1) % items.length;
        } else if (e.key === "ArrowUp") {
          nextIndex =
            currentIndex < 0
              ? items.length - 1
              : (currentIndex - 1 + items.length) % items.length;
        } else if (e.key === "Home") {
          nextIndex = 0;
        } else if (e.key === "End") {
          nextIndex = items.length - 1;
        }
        items[nextIndex].focus();
      }
    };
    const closeOnMove = () => setOpenMenuId(null);
    const list = listRef.current;
    document.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("keydown", onKeyDown, true);
    list?.addEventListener("scroll", closeOnMove, { passive: true });
    window.addEventListener("resize", closeOnMove);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown, true);
      list?.removeEventListener("scroll", closeOnMove);
      window.removeEventListener("resize", closeOnMove);
    };
  }, [openMenuId]);

  useEffect(() => {
    if (prevTabRef.current !== activeTab) {
      prevTabRef.current = activeTab;
      setTabDir(activeTab === "history" ? 1 : -1);
    }
  }, [activeTab]);

  const handleSwitchTab = (next: ActivityTab) => {
    if (next !== activeTab) {
      prevTabRef.current = next;
      setTabDir(next === "history" ? 1 : -1);
    }
    setOpenMenuId(null);
    onDismissToast();
    onTabChange(next);
  };

  const tabSlideClass =
    tabDir === 1 ? "dp-tab-slide-next" : tabDir === -1 ? "dp-tab-slide-prev" : "";

  const formatReminderSubline = (r: ReminderView, status: ReturnType<typeof reminderState>): string => {
    const peerPart =
      r.direction === "incoming"
        ? t.fromPeer(r.sender_name)
        : t.toPeer(r.target_name);
    if (status === "triggered") return `${peerPart} · ${t.triggeredLabel}`;
    if (status !== "active") {
      return `${peerPart} · ${t.pausedLabel}`;
    }
    const nextLabel = localizeNextTrigger(r.next_trigger_label) ??
      (r.snoozed_until_ms != null ? formatEpochShort(r.snoozed_until_ms) : null);
    if (nextLabel) {
      return `${peerPart} · ${t.nextTriggerPrefix(nextLabel)}`;
    }
    return `${peerPart} · ${t.triggeredLabel}`;
  };

  const activeMenuEntry = menu.item
    ? rowEntries.find(
        (e) => e.item.kind === "card" && e.item.rem.id === menu.item
      )
    : undefined;
  const activeMenuCard =
    activeMenuEntry?.item.kind === "card" ? activeMenuEntry.item.rem : undefined;
  const activeMenuRem = activeMenuCard
    ? reminders.find((r) => r.id === activeMenuCard.id) ?? activeMenuCard
    : undefined;
  const menuStatus = activeMenuRem && reminderState(activeMenuRem);
  const activeMenuLeaving = activeMenuEntry?.state === "leaving";
  const activeMenuEditable = activeMenuRem
    ? activeMenuRem.direction !== "incoming"
    : false;

  return (
    <div className="dp-reminders-view">
      <SegmentedPill
        ariaLabel={t.navActivity}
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
          reminders={reminders}
          contacts={contacts}
          tabSlideClass={tabSlideClass}
          onResendPing={onResendPing}
          onReplyHistory={onReplyHistory}
          onDeleteHistory={onDeleteHistory}
        />
      ) : (
        <div
          key="reminders"
          className={`dp-card-list${tabSlideClass ? ` ${tabSlideClass}` : ""}`}
          ref={listRef}
        >
          {rowEntries.length === 0 ? (
            <div className="dp-empty-state">{t.emptyReminders}</div>
          ) : (
            rowEntries.map(({ key, item: row, state }) => {
              const motionClass =
                state === "entering" ? " dp-item-pop" : state === "leaving" ? " is-leaving" : "";
              if (row.kind === "title") {
                return (
                  <div
                    key={key}
                    data-flip={key}
                    data-flip-leaving={state === "leaving" ? "true" : undefined}
                    className={`dp-list-group-title${motionClass}`}
                  >
                    {row.title}
                  </div>
                );
              }
              const rem = row.rem;
              const status = reminderState(rem);
              const leaving = state === "leaving";
              const editable = rem.direction !== "incoming";
              return (
                <div
                  key={key}
                  data-flip={key}
                  data-flip-leaving={leaving ? "true" : undefined}
                  aria-hidden={leaving || undefined}
                  className={`dp-reminder-card ${status !== "active" ? "paused" : ""} ${
                    menu.item === rem.id ? "menu-open" : ""
                  } ${editable ? "is-clickable" : ""}${motionClass}`}
                  onClick={editable && !leaving && !busy ? () => onEditReminder(rem.id) : undefined}
                >
                  <div className="dp-reminder-info">
                    <div className="dp-reminder-title">{rem.title}</div>
                    <div className="dp-reminder-sub">
                      {formatReminderSubline(rem, status)}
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
                      ref={(el) => {
                        if (el) triggerRefs.current.set(rem.id, el);
                        else triggerRefs.current.delete(rem.id);
                      }}
                      type="button"
                      className="dp-icon-ghost-btn"
                      disabled={busy || leaving}
                      onClick={() =>
                        setOpenMenuId((cur) => (cur === rem.id ? null : rem.id))
                      }
                      onKeyDown={(e) => {
                        if (e.key === "ArrowDown" && openMenuId !== rem.id && !busy && !leaving) {
                          e.preventDefault();
                          setOpenMenuId(rem.id);
                        }
                      }}
                      aria-label={`${t.moreActionsAria} · ${rem.title}`}
                      aria-haspopup="menu"
                      aria-expanded={openMenuId === rem.id}
                    >
                      <IconMore size={16} />
                    </button>
                  </div>
                </div>
              );
            })
          )}
        </div>
      )}

      {activeTab === "reminders" && menu.item && activeMenuRem && menuPlacement && (
        <OverlayPortal>
          <div
            key={menu.item}
            ref={portalMenuRef}
            role="menu"
            tabIndex={-1}
            aria-label={t.moreActionsAria}
            className={`dp-dropdown-menu dp-card-menu-portal ${
              menuPlacement.flipUp ? "flip-up" : ""
            } ${menu.closing ? "is-closing" : ""}`}
            style={{
              top: menuPlacement.flipUp ? "auto" : menuPlacement.top,
              bottom: menuPlacement.flipUp ? menuPlacement.bottom : "auto",
              right: menuPlacement.right,
            }}
          >
            {activeMenuEditable && (
              <button
                type="button"
                role="menuitem"
                disabled={busy || activeMenuLeaving || menu.closing}
                onClick={() => {
                  setOpenMenuId(null);
                  onEditReminder(activeMenuRem.id);
                }}
              >
                {t.edit}
              </button>
            )}
            {(menuStatus === "active" || menuStatus === "paused") && (
              <button
                type="button"
                role="menuitem"
                disabled={busy || activeMenuLeaving || menu.closing}
                onClick={() => {
                  const trigger = triggerRefs.current.get(activeMenuRem.id);
                  setOpenMenuId(null);
                  trigger?.focus();
                  void runAction(() =>
                    onToggleReminder(activeMenuRem.id, menuStatus === "paused")
                  );
                }}
              >
                {menuStatus === "active" ? t.menuPause : t.menuResume}
              </button>
            )}
            <button
              type="button"
              role="menuitem"
              className="danger"
              disabled={busy || activeMenuLeaving || menu.closing}
              onClick={() => {
                triggerRefs.current.get(activeMenuRem.id)?.focus();
                setOpenMenuId(null);
                setDeleteId(activeMenuRem.id);
              }}
            >
              {t.menuDelete}
            </button>
          </div>
        </OverlayPortal>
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
