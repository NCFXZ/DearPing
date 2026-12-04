import React, { useEffect, useMemo, useRef, useState } from "react";
import { useI18n } from "../i18n";
import { IconChevronDown, IconChevronLeft, IconChevronRight } from "./Icons";
import { OverlayPortal } from "./OverlayPortal";
import { usePresence } from "../utils/motion";
import { parseIsoDateOrToday } from "../utils/scheduleDefaults";

interface DateCardInputProps {
  value: string; // "YYYY-MM-DD"
  onChange: (next: string) => void;
  caption?: string;
}

function toIsoDate(d: Date): string {
  const y = String(d.getFullYear()).padStart(4, "0");
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}

function offsetDaysIso(offset: number): string {
  const d = new Date();
  d.setDate(d.getDate() + offset);
  return toIsoDate(d);
}

const FOCUSABLE_SELECTOR =
  'button:not(:disabled), [href], input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

export const DateCardInput: React.FC<DateCardInputProps> = ({
  value,
  onChange,
  caption,
}) => {
  const { t, formatIsoDate, formatMonthYear } = useI18n();
  const [open, setOpen] = useState(false);
  const sheet = usePresence(open);
  const selectedDate = useMemo(() => parseIsoDateOrToday(value), [value]);
  const [viewYear, setViewYear] = useState(selectedDate.getFullYear());
  const [viewMonth, setViewMonth] = useState(selectedDate.getMonth());
  const [monthDir, setMonthDir] = useState<-1 | 0 | 1>(0);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const dialogRef = useRef<HTMLDivElement>(null);
  const previousFocusRef = useRef<HTMLElement | null>(null);
  const wasOpenRef = useRef(false);

  const todayIso = toIsoDate(new Date());

  useEffect(() => {
    if (open) {
      const d = parseIsoDateOrToday(value);
      setViewYear(d.getFullYear());
      setViewMonth(d.getMonth());
      setMonthDir(0);
    }
  }, [open, value]);

  useEffect(() => {
    if (!sheet.item) {
      setMonthDir(0);
    }
  }, [sheet.item]);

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
      if (e.key === "Escape") {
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
    return () => window.removeEventListener("keydown", onKey, true);
  }, [open]);

  const calendarCells = useMemo(() => {
    const firstDay = new Date(viewYear, viewMonth, 1);
    // Monday-first weekday index (0 = Mon ... 6 = Sun)
    const startOffset = (firstDay.getDay() + 6) % 7;
    const daysInMonth = new Date(viewYear, viewMonth + 1, 0).getDate();
    const cells: Array<{ iso: string; day: number } | null> = [];
    for (let i = 0; i < startOffset; i++) cells.push(null);
    for (let day = 1; day <= daysInMonth; day++) {
      cells.push({
        iso: toIsoDate(new Date(viewYear, viewMonth, day)),
        day,
      });
    }
    return cells;
  }, [viewYear, viewMonth]);

  const shiftMonth = (delta: number) => {
    setMonthDir(delta > 0 ? 1 : -1);
    const d = new Date(viewYear, viewMonth + delta, 1);
    setViewYear(d.getFullYear());
    setViewMonth(d.getMonth());
  };

  const monthSlideClass =
    monthDir === 1
      ? " dp-cal-slide-next"
      : monthDir === -1
      ? " dp-cal-slide-prev"
      : "";
  const monthKey = `${viewYear}-${viewMonth}`;

  const selectIso = (iso: string) => {
    onChange(iso);
    setOpen(false);
  };

  return (
    <div ref={rootRef} className="dp-time-card-wrap">
      <button
        ref={triggerRef}
        type="button"
        className="dp-picker-card"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => {
          if (!open) setMonthDir(0);
          setOpen((v) => !v);
        }}
      >
        <span className="dp-card-caption">{caption ?? t.dateCaption}</span>
        <span className="dp-picker-display">
          <span className="dp-picker-value">{formatIsoDate(value)}</span>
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
              className="dp-sheet dp-date-popover"
              role="dialog"
              aria-modal="true"
              aria-label={t.selectDateAria}
              tabIndex={-1}
            >
              <div className="dp-date-pop-header">
                <button
                  type="button"
                  className="dp-circle-step-btn"
                  onClick={() => shiftMonth(-1)}
                  aria-label={t.prevMonth}
                >
                  <IconChevronLeft size={14} />
                </button>
                <span key={monthKey} className={`dp-date-pop-title${monthSlideClass}`}>
                  {formatMonthYear(viewYear, viewMonth)}
                </span>
                <button
                  type="button"
                  className="dp-circle-step-btn"
                  onClick={() => shiftMonth(1)}
                  aria-label={t.nextMonth}
                >
                  <IconChevronRight size={14} />
                </button>
              </div>

              <div className="dp-date-shortcuts">
                {[
                  { label: t.today, iso: offsetDaysIso(0) },
                  { label: t.tomorrow, iso: offsetDaysIso(1) },
                  { label: t.dayAfterTomorrow, iso: offsetDaysIso(2) },
                ].map((s) => (
                  <button
                    key={s.label}
                    type="button"
                    className={`dp-date-shortcut-pill ${
                      value === s.iso ? "active" : ""
                    }`}
                    onClick={() => selectIso(s.iso)}
                  >
                    {s.label}
                  </button>
                ))}
              </div>

              <div className="dp-cal-weekdays">
                {t.weekdays.map((w) => (
                  <span key={w}>{w}</span>
                ))}
              </div>

              <div key={monthKey} className={`dp-cal-grid${monthSlideClass}`}>
                {calendarCells.map((cell, idx) =>
                  cell ? (
                    <button
                      key={cell.iso}
                      type="button"
                      className={`dp-cal-day ${
                        cell.iso === value ? "selected" : ""
                      } ${cell.iso === todayIso ? "today" : ""}`}
                      onClick={() => selectIso(cell.iso)}
                    >
                      {cell.day}
                    </button>
                  ) : (
                    <span key={`empty-${idx}`} className="dp-cal-empty" />
                  )
                )}
              </div>
            </div>
          </div>
        </OverlayPortal>
      )}
    </div>
  );
};
