import React, { useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
import type { Contact, HistoryEntry, InstantPing } from "../types";
import { historyResendAction } from "../utils/historyActions";
import { createAsyncActionRunner } from "../utils/asyncAction";
import { useFlip, usePresence, usePresenceList } from "../utils/motion";
import { ConfirmSheet } from "./ConfirmSheet";
import { IconMore } from "./Icons";

interface HistoryViewProps {
  history: HistoryEntry[];
  instantPings: InstantPing[];
  contacts: Contact[];
  onResendPing: (historyId: string) => void;
  onDeleteHistory: (id: string) => Promise<void>;
}

/** History actions only affect this user's record or prepare a new send for confirmation. */
export const HistoryView: React.FC<HistoryViewProps> = ({ history, instantPings, contacts, onResendPing, onDeleteHistory }) => {
  const { t, formatEpochDateTime, localizeHistoryDetail, localizeHistoryTitle, localizeError } = useI18n();
  const [openMenuId, setOpenMenuId] = useState<string | null>(null);
  const menu = usePresence(openMenuId);
  const [deleteTarget, setDeleteTarget] = useState<HistoryEntry | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const actionRunner = useRef(createAsyncActionRunner()).current;
  const menuRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const entries = usePresenceList(history, item => item.id);
  useFlip(listRef, JSON.stringify(entries.map(entry => [entry.key, entry.state === "leaving"])));

  useEffect(() => {
    if (openMenuId && !history.some(item => item.id === openMenuId)) setOpenMenuId(null);
    if (deleteTarget && !history.some(item => item.id === deleteTarget.id)) setConfirmDelete(false);
  }, [history, openMenuId, deleteTarget]);
  useEffect(() => {
    if (!openMenuId) return;
    const outside = (event: MouseEvent) => {
      if (!menuRef.current?.contains(event.target as Node)) setOpenMenuId(null);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault(); event.stopPropagation(); setOpenMenuId(null);
    };
    document.addEventListener("mousedown", outside);
    window.addEventListener("keydown", escape, true);
    return () => { document.removeEventListener("mousedown", outside); window.removeEventListener("keydown", escape, true); };
  }, [openMenuId]);

  const remove = async () => {
    if (!deleteTarget) return;
    setError(""); setConfirmDelete(false);
    await actionRunner(() => onDeleteHistory(deleteTarget.id), {
      onBusy: setBusy, onError: failure => setError(localizeError(failure, t.actionFailed)),
    });
  };

  return <>
    {error && <div className="dp-error-msg" role="alert">{error}</div>}
    <div ref={listRef} className={`dp-card-list dp-panel-fade ${menu.item ? "has-open-menu" : ""}`}>
      {entries.length === 0 ? <div className="dp-empty-state">{t.historyEmpty}</div> : entries.map(entry => {
        const item = history.find(row => row.id === entry.key) ?? entry.item;
        const leaving = entry.state === "leaving";
        const detail = localizeHistoryDetail(item.detail);
        const title = localizeHistoryTitle(item);
        const resend = historyResendAction(item, instantPings, contacts);
        const available = resend.visible && "draft" in resend;
        const resendTitle = resend.visible && "reason" in resend
          ? resend.reason === "messageMissing" ? t.historyMessageMissing : t.historyRecipientUnavailable
          : t.historyResend;
        const flipUp = history.length >= 2 && item.id === history[history.length - 1]?.id;
        return <div key={item.id} data-flip={item.id} aria-hidden={leaving || undefined}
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
          <div className="dp-card-menu-anchor" ref={menu.item === item.id ? menuRef : undefined}>
            <button type="button" className="dp-icon-ghost-btn" disabled={busy || leaving} aria-label={`${t.moreActionsAria} · ${title}`}
              aria-haspopup="menu" aria-expanded={openMenuId === item.id}
              onClick={() => setOpenMenuId(current => current === item.id ? null : item.id)}><IconMore size={16} /></button>
            {menu.item === item.id && <div role="menu" aria-label={t.moreActionsAria}
              className={`dp-dropdown-menu ${flipUp ? "flip-up" : ""} ${menu.closing ? "is-closing" : ""}`}>
              {resend.visible && <button type="button" role="menuitem" disabled={!available || busy || leaving || menu.closing}
                title={resendTitle} onClick={() => { setOpenMenuId(null); onResendPing(item.id); }}>{t.historyResend}</button>}
              <button type="button" role="menuitem" className="danger" disabled={busy || leaving || menu.closing}
                onClick={() => { setOpenMenuId(null); setDeleteTarget(item); setConfirmDelete(true); }}>{t.historyDelete}</button>
            </div>}
          </div>
        </div>;
      })}
    </div>
    <ConfirmSheet open={confirmDelete} title={t.historyDeleteTitle} desc={t.historyDeleteDesc}
      cancelLabel={t.cancel} confirmLabel={t.historyDelete} onCancel={() => setConfirmDelete(false)} onConfirm={() => void remove()} />
  </>;
};
