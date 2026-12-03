import React, { useEffect, useId } from "react";
import { usePresence } from "../utils/motion";
import { OverlayPortal } from "./OverlayPortal";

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

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onCancel();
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
          className="dp-sheet dp-confirm-sheet"
          role="alertdialog"
          aria-modal="true"
          aria-labelledby={titleId}
          onClick={(e) => e.stopPropagation()}
        >
          <div id={titleId} className="dp-confirm-sheet-title">
            {title}
          </div>
          <p className="dp-confirm-sheet-desc">{desc}</p>
          <div className="dp-confirm-sheet-actions">
            <button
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
