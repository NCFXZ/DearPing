import React, { useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
import { IconChevronDown } from "./Icons";
import { OverlayPortal } from "./OverlayPortal";
import { WheelPicker } from "./WheelPicker";
import { usePresence } from "../utils/motion";

interface TimeCardInputProps {
  value: string; // "HH:MM"
  onChange: (next: string) => void;
  /** 默认「时间」；null = 不显示（上方已有区块标题，如「每天提醒时间」列表） */
  caption?: string | null;
}

function parseHHMM(raw: string): [number, number] {
  const [hStr, mStr] = raw.split(":");
  const h = Math.max(0, Math.min(23, Number(hStr) || 0));
  const m = Math.max(0, Math.min(59, Number(mStr) || 0));
  return [h, m];
}

function formatHHMM(h: number, m: number): string {
  return `${String(((h % 24) + 24) % 24).padStart(2, "0")}:${String(
    ((m % 60) + 60) % 60
  ).padStart(2, "0")}`;
}

const FOCUSABLE_SELECTOR =
  'button:not(:disabled), [href], input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

export const TimeCardInput: React.FC<TimeCardInputProps> = ({
  value,
  onChange,
  caption,
}) => {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const sheet = usePresence(open);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const dialogRef = useRef<HTMLDivElement>(null);
  const previousFocusRef = useRef<HTMLElement | null>(null);
  const wasOpenRef = useRef(false);
  const [hour, minute] = parseHHMM(value);

  useEffect(() => {
    if (open) {
      wasOpenRef.current = true;
      previousFocusRef.current =
        document.activeElement instanceof HTMLElement
          ? document.activeElement
          : triggerRef.current;
      const dialog = dialogRef.current;
      const first = dialog?.querySelector<HTMLElement>(FOCUSABLE_SELECTOR);
      (first ?? dialog)?.focus();
      return;
    }
    if (wasOpenRef.current) {
      wasOpenRef.current = false;
      const target = triggerRef.current?.isConnected
        ? triggerRef.current
        : previousFocusRef.current?.isConnected
        ? previousFocusRef.current
        : null;
      previousFocusRef.current = null;
      target?.focus();
    }
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" || e.key === "Enter") {
        e.preventDefault();
        e.stopPropagation();
        setOpen(false);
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
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
    };
  }, [open]);

  const setHour = (h: number) => onChange(formatHHMM(h, minute));
  const setMinute = (m: number) => onChange(formatHHMM(hour, m));

  return (
    <div ref={rootRef} className="dp-time-card-wrap">
      <button
        ref={triggerRef}
        type="button"
        className="dp-picker-card"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        {caption !== null && (
          <span className="dp-card-caption">{caption ?? t.timeCaption}</span>
        )}
        <span className="dp-picker-display">
          <span className="dp-picker-value">{formatHHMM(hour, minute)}</span>
          <IconChevronDown
            size={14}
            className={`dp-chevron ${open ? "rotated" : ""}`}
          />
        </span>
      </button>

      {sheet.item && (
        <OverlayPortal>
          <div
            className={`dp-time-modal-backdrop ${sheet.closing ? "is-closing" : ""}`}
            onMouseDown={(e) => {
              if (e.target === e.currentTarget) setOpen(false);
            }}
          >
            <div
              ref={dialogRef}
              className="dp-sheet dp-time-popover"
              role="dialog"
              aria-modal="true"
              aria-label={t.selectTimeAria}
              tabIndex={-1}
            >
              <div className="dp-time-pop-header">
                <span className="dp-time-pop-title">{t.selectTimeAria}</span>
                <button
                  type="button"
                  className="dp-pill-done-btn"
                  onClick={() => setOpen(false)}
                >
                  {t.done}
                </button>
              </div>

              <div className="dp-time-wheels">
                <WheelPicker count={24} value={hour} onChange={setHour} label={t.hoursLabel} />
                <span className="dp-time-wheels-sep" aria-hidden="true">:</span>
                <WheelPicker count={60} value={minute} onChange={setMinute} label={t.minutesLabel} />
              </div>
            </div>
          </div>
        </OverlayPortal>
      )}
    </div>
  );
};
