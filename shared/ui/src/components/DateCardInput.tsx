import React, { useEffect, useMemo, useRef, useState } from "react";
import { useI18n } from "../i18n";
import { IconChevronDown, IconChevronLeft, IconChevronRight } from "./Icons";
import { OverlayPortal } from "./OverlayPortal";
import { usePresence } from "../utils/motion";

interface DateCardInputProps {
  value: string; // "YYYY-MM-DD"
  onChange: (next: string) => void;
  caption?: string;
}

function toIsoDate(d: Date): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}

function parseIsoDate(iso: string): Date {
  const [y, m, d] = iso.split("-").map(Number);
  if (!y || !m || !d) return new Date();
  return new Date(y, m - 1, d);
}

function offsetDaysIso(offset: number): string {
  const d = new Date();
  d.setDate(d.getDate() + offset);
  return toIsoDate(d);
}

export const DateCardInput: React.FC<DateCardInputProps> = ({
  value,
  onChange,
  caption,
}) => {
  const { t, formatIsoDate, formatMonthYear } = useI18n();
  const [open, setOpen] = useState(false);
  const sheet = usePresence(open);
  const selectedDate = useMemo(() => parseIsoDate(value), [value]);
  const [viewYear, setViewYear] = useState(selectedDate.getFullYear());
  const [viewMonth, setViewMonth] = useState(selectedDate.getMonth());
  const rootRef = useRef<HTMLDivElement>(null);

  const todayIso = toIsoDate(new Date());

  useEffect(() => {
    if (open) {
      const d = parseIsoDate(value);
      setViewYear(d.getFullYear());
      setViewMonth(d.getMonth());
    }
  }, [open, value]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setOpen(false);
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
    const d = new Date(viewYear, viewMonth + delta, 1);
    setViewYear(d.getFullYear());
    setViewMonth(d.getMonth());
  };

  const selectIso = (iso: string) => {
    onChange(iso);
    setOpen(false);
  };

  return (
    <div ref={rootRef} className="dp-time-card-wrap">
      <button
        type="button"
        className={`dp-picker-card ${open ? "focused" : ""}`}
        onClick={() => setOpen((v) => !v)}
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
            <div className="dp-sheet dp-date-popover" role="dialog" aria-label={t.selectDateAria}>
              <div className="dp-date-pop-header">
                <button
                  type="button"
                  className="dp-circle-step-btn"
                  onClick={() => shiftMonth(-1)}
                  aria-label={t.prevMonth}
                >
                  <IconChevronLeft size={14} />
                </button>
                <span className="dp-date-pop-title">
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

              <div className="dp-cal-grid">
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
