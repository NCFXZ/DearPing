import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
import type { Contact, HistoryEntry, InstantPing, ReminderView } from "../types";
import { historyReplyAction, historyResendAction } from "../utils/historyActions";
import { createAsyncActionRunner } from "../utils/asyncAction";
import { useFlip, usePresence, usePresenceList } from "../utils/motion";
import { ConfirmSheet } from "./ConfirmSheet";
import { IconMore } from "./Icons";
import { OVERLAY_ROOT_ID, OverlayPortal } from "./OverlayPortal";

interface HistoryViewProps {
  history: HistoryEntry[];
  instantPings: InstantPing[];
  reminders: ReminderView[];
  contacts: Contact[];
  tabSlideClass?: string;
  onResendPing: (historyId: string) => void;
  onReplyHistory: (historyId: string) => void;
  onDeleteHistory: (id: string) => Promise<void>;
}

interface CardMenuPlacement {
  top?: number;
  bottom?: number;
  right: number;
  flipUp: boolean;
}

const CARD_MENU_EST_HEIGHT = 120;

/** History actions only affect this user's record or prepare a new send for confirmation. */
export const HistoryView: React.FC<HistoryViewProps> = ({ history, instantPings, reminders, contacts, tabSlideClass, onResendPing, onReplyHistory, onDeleteHistory }) => {
  const { t, formatEpochDateTime, localizeHistoryDetail, localizeHistoryTitle, localizeError } = useI18n();
  const [openMenuId, setOpenMenuId] = useState<string | null>(null);
  const [menuPlacement, setMenuPlacement] = useState<CardMenuPlacement | null>(null);
  const menu = usePresence(openMenuId);
  const [deleteTarget, setDeleteTarget] = useState<HistoryEntry | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const actionRunner = useRef(createAsyncActionRunner()).current;
  const portalMenuRef = useRef<HTMLDivElement | null>(null);
  const triggerRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const focusedMenuIdRef = useRef<string | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const entries = usePresenceList(history, item => item.id);
  useFlip(listRef, JSON.stringify(entries.map(entry => [entry.key, entry.state === "leaving"])));

  useEffect(() => {
    if (openMenuId && !history.some(item => item.id === openMenuId)) setOpenMenuId(null);
    if (deleteTarget && !history.some(item => item.id === deleteTarget.id)) setConfirmDelete(false);
  }, [history, openMenuId, deleteTarget]);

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

  useEffect(() => {
    if (!openMenuId) return;
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node;
      const trigger = triggerRefs.current.get(openMenuId);
      if (portalMenuRef.current?.contains(target) || trigger?.contains(target)) {
        return;
      }
      setOpenMenuId(null);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" || event.key === "Tab") {
        event.preventDefault();
        event.stopPropagation();
        const trigger = triggerRefs.current.get(openMenuId);
        setOpenMenuId(null);
        trigger?.focus();
        return;
      }
      if (
        event.key === "ArrowDown" ||
        event.key === "ArrowUp" ||
        event.key === "Home" ||
        event.key === "End"
      ) {
        const items = getEnabledMenuItems();
        if (items.length === 0) return;
        event.preventDefault();
        event.stopPropagation();
        const currentIndex = items.indexOf(
          document.activeElement as HTMLButtonElement
        );
        let nextIndex = 0;
        if (event.key === "ArrowDown") {
          nextIndex = currentIndex < 0 ? 0 : (currentIndex + 1) % items.length;
        } else if (event.key === "ArrowUp") {
          nextIndex =
            currentIndex < 0
              ? items.length - 1
              : (currentIndex - 1 + items.length) % items.length;
        } else if (event.key === "Home") {
          nextIndex = 0;
        } else if (event.key === "End") {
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

  const remove = async () => {
    if (!deleteTarget) return;
    setError(""); setConfirmDelete(false);
    await actionRunner(() => onDeleteHistory(deleteTarget.id), {
      onBusy: setBusy, onError: failure => setError(localizeError(failure, t.actionFailed)),
    });
  };

  const activeMenuEntry = menu.item ? entries.find(entry => entry.key === menu.item) : undefined;
  const activeMenuItem = activeMenuEntry
    ? (history.find(row => row.id === activeMenuEntry.key) ?? activeMenuEntry.item)
    : undefined;
  const activeMenuLeaving = activeMenuEntry?.state === "leaving";
  const activeResend = activeMenuItem
    ? historyResendAction(activeMenuItem, instantPings, contacts)
    : null;
  const activeAvailable = Boolean(activeResend?.visible && "draft" in activeResend);
  const activeResendTitle =
    activeResend?.visible && "reason" in activeResend
      ? activeResend.reason === "messageMissing"
        ? t.historyMessageMissing
        : t.historyRecipientUnavailable
      : t.historyResend;
  const activeReply = activeMenuItem
    ? historyReplyAction(activeMenuItem, instantPings, reminders, contacts)
    : null;
  const activeReplyAvailable = Boolean(activeReply?.visible && "draft" in activeReply);
  const activeReplyTitle =
    activeReply?.visible && "reason" in activeReply
      ? activeReply.reason === "messageMissing"
        ? t.historyReplyMessageMissing
        : t.historyRecipientUnavailable
      : t.historyReply;

  return <>
    {error && <div className="dp-error-msg" role="alert">{error}</div>}
    <div ref={listRef} className={`dp-card-list${tabSlideClass ? ` ${tabSlideClass}` : ""}`}>
      {entries.length === 0 ? <div className="dp-empty-state">{t.historyEmpty}</div> : entries.map(entry => {
        const item = history.find(row => row.id === entry.key) ?? entry.item;
        const leaving = entry.state === "leaving";
        const detail = localizeHistoryDetail(item.detail, item.peer_name);
        const title = localizeHistoryTitle(item);
        return <div key={item.id} data-flip={item.id} data-flip-leaving={leaving ? "true" : undefined} aria-hidden={leaving || undefined}
          className={`dp-reminder-card${menu.item === item.id ? " menu-open" : ""}${entry.state === "entering" ? " dp-item-pop" : leaving ? " is-leaving" : ""}`}>
          {/* 标题 + 右上时间；第二行状态胶囊在前、说明单行省略，右侧只留「…」 */}
          <div className="dp-reminder-info">
            <div className="dp-history-top-row">
              <span className="dp-reminder-title" title={title}>{title}</span>
              <span className="dp-history-time">{formatEpochDateTime(item.timestamp_ms)}</span>
            </div>
            <div className="dp-history-meta">
              <span className={`dp-status-chip status-${item.status}`}>{t.historyStatus[item.status]}</span>
              <span className="dp-history-detail" title={detail}>{detail}</span>
            </div>
          </div>
          <div className="dp-card-menu-anchor">
            <button
              ref={el => {
                if (el) triggerRefs.current.set(item.id, el);
                else triggerRefs.current.delete(item.id);
              }}
              type="button"
              className="dp-icon-ghost-btn"
              disabled={busy || leaving}
              aria-label={`${t.moreActionsAria} · ${title}`}
              aria-haspopup="menu"
              aria-expanded={openMenuId === item.id}
              onClick={() => setOpenMenuId(current => current === item.id ? null : item.id)}
              onKeyDown={e => {
                if (e.key === "ArrowDown" && openMenuId !== item.id && !busy && !leaving) {
                  e.preventDefault();
                  setOpenMenuId(item.id);
                }
              }}
            >
              <IconMore size={16} />
            </button>
          </div>
        </div>;
      })}
    </div>
    {menu.item && activeMenuItem && menuPlacement && (
      <OverlayPortal>
        <div
          key={menu.item}
          ref={portalMenuRef}
          role="menu"
          tabIndex={-1}
          aria-label={t.moreActionsAria}
          className={`dp-dropdown-menu dp-card-menu-portal ${menuPlacement.flipUp ? "flip-up" : ""} ${menu.closing ? "is-closing" : ""}`}
          style={{
            top: menuPlacement.flipUp ? "auto" : menuPlacement.top,
            bottom: menuPlacement.flipUp ? menuPlacement.bottom : "auto",
            right: menuPlacement.right,
          }}
        >
          {activeResend?.visible && (
            <button
              type="button"
              role="menuitem"
              disabled={!activeAvailable || busy || activeMenuLeaving || menu.closing}
              title={activeResendTitle}
              onClick={() => {
                setOpenMenuId(null);
                onResendPing(activeMenuItem.id);
              }}
            >
              {t.historyResend}
            </button>
          )}
          {activeReply?.visible && (
            <button
              type="button"
              role="menuitem"
              disabled={!activeReplyAvailable || busy || activeMenuLeaving || menu.closing}
              title={activeReplyTitle}
              onClick={() => {
                setOpenMenuId(null);
                onReplyHistory(activeMenuItem.id);
              }}
            >
              {t.historyReply}
            </button>
          )}
          <button
            type="button"
            role="menuitem"
            className="danger"
            disabled={busy || activeMenuLeaving || menu.closing}
            onClick={() => {
              triggerRefs.current.get(activeMenuItem.id)?.focus();
              setOpenMenuId(null);
              setDeleteTarget(activeMenuItem);
              setConfirmDelete(true);
            }}
          >
            {t.historyDelete}
          </button>
        </div>
      </OverlayPortal>
    )}
    <ConfirmSheet open={confirmDelete} title={t.historyDeleteTitle} desc={t.historyDeleteDesc}
      cancelLabel={t.cancel} confirmLabel={t.historyDelete} onCancel={() => setConfirmDelete(false)} onConfirm={() => void remove()} />
  </>;
};
