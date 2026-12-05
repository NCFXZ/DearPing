import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { isComposingKey } from "../utils/keyboard";

export interface SegmentedOption<T extends string = string> {
  value: T;
  label: string;
  title?: string;
  trailing?: React.ReactNode;
  trailingKey?: string;
}

/** 轨道内边距 = 滑块透明边框宽度（px），与 styles.css 保持一致 */
const THUMB_INSET = 3;

interface SegmentedPillProps<T extends string = string> {
  options: SegmentedOption<T>[];
  value: T;
  onChange: (value: T) => void;
  ariaLabel: string;
  size?: "md" | "lg";
  className?: string;
  disabled?: boolean;
}

export function SegmentedPill<T extends string = string>({
  options,
  value,
  onChange,
  ariaLabel,
  size = "md",
  className = "",
  disabled = false,
}: SegmentedPillProps<T>): React.ReactElement {
  const trackRef = useRef<HTMLDivElement>(null);
  const btnRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const prevValueRef = useRef(value);
  const valueRef = useRef(value);
  valueRef.current = value;
  const [thumb, setThumb] = useState<{
    left: number;
    width: number;
    ready: boolean;
  }>({ left: 0, width: 0, ready: false });
  const thumbRef = useRef(thumb);
  thumbRef.current = thumb;
  const [animated, setAnimated] = useState(false);

  const measure = (shouldAnimate: boolean) => {
    const activeBtn = btnRefs.current.get(valueRef.current);
    if (!activeBtn) return;
    // 滑块含 3px 透明边框（见 .dp-segment-thumb），可见区域与按钮重合
    const left = activeBtn.offsetLeft - THUMB_INSET;
    const width = activeBtn.offsetWidth + THUMB_INSET * 2;
    const prev = thumbRef.current;
    if (prev.ready && prev.left === left && prev.width === width) return;
    const next = { left, width, ready: true };
    thumbRef.current = next;
    setAnimated(shouldAnimate && prev.ready);
    setThumb(next);
  };

  const optionsKey = options
    .map((o) => `${o.value}:${o.label}:${o.trailingKey ?? ""}`)
    .join("|");

  useLayoutEffect(() => {
    const valueChanged = prevValueRef.current !== value;
    prevValueRef.current = value;
    measure(valueChanged);
  }, [value, options.length, optionsKey]);

  useEffect(() => {
    const el = trackRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => measure(false));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const tabStop = options.find((option) => option.value === value)?.value ?? options[0]?.value;

  function navigate(event: React.KeyboardEvent<HTMLButtonElement>, index: number) {
    if (event.altKey || event.ctrlKey || event.metaKey || isComposingKey(event.nativeEvent)) return;
    let nextIndex: number;
    switch (event.key) {
      case "ArrowLeft": nextIndex = (index + options.length - 1) % options.length; break;
      case "ArrowRight": nextIndex = (index + 1) % options.length; break;
      case "Home": nextIndex = 0; break;
      case "End": nextIndex = options.length - 1; break;
      default: return;
    }
    const next = options[nextIndex].value;
    event.preventDefault();
    btnRefs.current.get(next)?.focus();
    if (next !== value) onChange(next);
  }

  return (
    <div
      ref={trackRef}
      className={`dp-segment dp-segment-${size} ${className}`}
      role="tablist"
      aria-label={ariaLabel}
    >
      {thumb.ready && (
        <div
          className={`dp-segment-thumb${animated ? " is-animated" : ""}`}
          style={{
            width: thumb.width,
            transform: `translateX(${thumb.left}px)`,
          }}
          aria-hidden="true"
        />
      )}

      {options.map((opt, index) => {
        const isActive = opt.value === value;
        return (
          <button
            key={opt.value}
            ref={(node) => {
              if (node) btnRefs.current.set(opt.value, node);
              else btnRefs.current.delete(opt.value);
            }}
            type="button"
            disabled={disabled}
            role="tab"
            aria-selected={isActive}
            tabIndex={opt.value === tabStop ? 0 : -1}
            title={opt.title}
            className={`dp-segment-btn ${isActive ? "active" : ""}`}
            onClick={() => onChange(opt.value)}
            onKeyDown={(event) => navigate(event, index)}
          >
            <span>{opt.label}</span>
            {opt.trailing}
          </button>
        );
      })}
    </div>
  );
}
