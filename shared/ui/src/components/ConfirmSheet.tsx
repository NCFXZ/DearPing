import React, { useEffect, useId, useRef } from "react";
import { usePresence } from "../utils/motion";
import { OverlayPortal } from "./OverlayPortal";

const FOCUSABLE_SELECTOR =
  'button:not(:disabled), [href], input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

interface ConfirmSheetProps {
  /** 是否显示；关闭后保留一个出场动画周期（期间文案沿用当前 props） */
  open: boolean;
  title: string;
  desc: string;
  cancelLabel: string;
  confirmLabel: string;
  onCancel: () => void;
  onConfirm: () => void;
}

/** 二次确认浮层（UI设计规范 §9.13）：经 OverlayPortal 覆盖整张卡片，Esc / 点遮罩取消。 */
export const ConfirmSheet: React.FC<ConfirmSheetProps> = ({
  open,
  title,
  desc,
  cancelLabel,
  confirmLabel,
  onCancel,
  onConfirm,
}) => {
  const presence = usePresence(open);
  const titleId = useId();
  const descId = useId();
  const dialogRef = useRef<HTMLDivElement>(null);
  const cancelBtnRef = useRef<HTMLButtonElement>(null);
  const previousFocusRef = useRef<HTMLElement | null>(null);
  const wasOpenRef = useRef(false);

  useEffect(() => {
    if (open) {
      wasOpenRef.current = true;
      previousFocusRef.current =
        document.activeElement instanceof HTMLElement
          ? document.activeElement
          : null;
      // Focus cancel button first so accidental Enter cannot confirm a destructive action
      (cancelBtnRef.current ?? dialogRef.current)?.focus();
      return;
    }
    if (wasOpenRef.current) {
      wasOpenRef.current = false;
      const prev = previousFocusRef.current;
      previousFocusRef.current = null;
      if (prev && prev.isConnected) {
        prev.focus();
      }
    }
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onCancel();
        return;
      }
      if (e.key === "Tab") {
        const dialog = dialogRef.current;
        if (!dialog) return;
        const focusables = Array.from(
          dialog.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)
        );
        if (focusables.length === 0) {
          e.preventDefault();
          return;
        }
        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        const active = document.activeElement as HTMLElement | null;
        if (e.shiftKey) {
          if (!active || active === first || !focusables.includes(active)) {
            e.preventDefault();
            last.focus();
          }
        } else {
          if (!active || active === last || !focusables.includes(active)) {
            e.preventDefault();
            first.focus();
          }
        }
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [open, onCancel]);

  if (!presence.item) return null;

  return (
    <OverlayPortal>
      <div
        className={`dp-time-modal-backdrop ${presence.closing ? "is-closing" : ""}`}
        onClick={onCancel}
      >
        <div
          ref={dialogRef}
          className="dp-sheet dp-confirm-sheet"
          role="alertdialog"
          aria-modal="true"
          aria-labelledby={titleId}
          aria-describedby={descId}
          tabIndex={-1}
          onClick={(e) => e.stopPropagation()}
        >
          <div id={titleId} className="dp-confirm-sheet-title">
            {title}
          </div>
          <p id={descId} className="dp-confirm-sheet-desc">
            {desc}
          </p>
          <div className="dp-confirm-sheet-actions">
            <button
              ref={cancelBtnRef}
              type="button"
              className="dp-soft-btn"
              disabled={presence.closing}
              onClick={onCancel}
            >
              {cancelLabel}
            </button>
            <button
              type="button"
              className="dp-danger-btn"
              disabled={presence.closing}
              onClick={onConfirm}
            >
              {confirmLabel}
            </button>
          </div>
        </div>
      </div>
    </OverlayPortal>
  );
};
