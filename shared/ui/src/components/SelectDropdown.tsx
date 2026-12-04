import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { IconCheck, IconChevronDown } from "./Icons";
import { OVERLAY_ROOT_ID, OverlayPortal } from "./OverlayPortal";
import { usePresence } from "../utils/motion";

export interface SelectOption<T extends string = string> {
  value: T;
  label: string;
  leading?: React.ReactNode;
  trailing?: React.ReactNode;
  badge?: string;
  title?: string;
}

interface SelectDropdownProps<T extends string = string> {
  options: SelectOption<T>[];
  value: T;
  onChange: (value: T) => void;
  size?: "md" | "sm";
  align?: "left" | "right";
  minMenuWidth?: number;
  ariaLabel?: string;
  unavailableLabel?: string;
  className?: string;
}

interface MenuPlacement {
  top?: number;
  bottom?: number;
  left: number;
  width: number;
  flipUp: boolean;
}

export function SelectDropdown<T extends string = string>({
  options,
  value,
  onChange,
  size = "md",
  align = "left",
  minMenuWidth,
  ariaLabel,
  unavailableLabel,
  className = "",
}: SelectDropdownProps<T>): React.ReactElement {
  const [open, setOpen] = useState(false);
  const [placement, setPlacement] = useState<MenuPlacement | null>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const optionRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const hasFocusedOpenRef = useRef(false);
  const menuPresence = usePresence(open);

  const selected: SelectOption<T> | undefined = options.find((o) => o.value === value) ??
    (unavailableLabel ? { value, label: unavailableLabel, title: unavailableLabel } : options[0]);

  const computePlacement = () => {
    const trigger = triggerRef.current;
    const overlayRoot = document.getElementById(OVERLAY_ROOT_ID);
    if (!trigger || !overlayRoot) return;

    const tr = trigger.getBoundingClientRect();
    const or = overlayRoot.getBoundingClientRect();

    const width =
      size === "md"
        ? tr.width
        : Math.max(minMenuWidth ?? 124, tr.width);

    const rowH = size === "md" ? 34 : 30;
    const estH = Math.min(220, options.length * rowH + 10);
    const spaceBelow = or.bottom - tr.bottom - 12;
    const spaceAbove = tr.top - or.top - 12;
    const flipUp = spaceBelow < estH && spaceAbove > spaceBelow;

    const rawLeft =
      align === "right"
        ? tr.right - or.left - width
        : tr.left - or.left;
    const left = Math.max(12, Math.min(rawLeft, or.width - width - 12));

    if (flipUp) {
      setPlacement({
        bottom: or.bottom - tr.top + 4,
        left,
        width,
        flipUp: true,
      });
    } else {
      setPlacement({
        top: tr.bottom - or.top + 4,
        left,
        width,
        flipUp: false,
      });
    }
  };

  useLayoutEffect(() => {
    if (open) {
      computePlacement();
    }
  }, [open, options.length]);

  useEffect(() => {
    if (!open) {
      hasFocusedOpenRef.current = false;
      return;
    }
    if (!placement || hasFocusedOpenRef.current) return;
    const selectedIndex = options.findIndex((o) => o.value === value);
    const targetIndex = selectedIndex >= 0 ? selectedIndex : 0;
    const targetEl = optionRefs.current[targetIndex];
    if (targetEl) {
      hasFocusedOpenRef.current = true;
      targetEl.focus({ preventScroll: true });
      targetEl.scrollIntoView({ block: "nearest" });
    }
  }, [open, placement, options, value]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" || e.key === "Tab") {
        e.preventDefault();
        e.stopPropagation();
        setOpen(false);
        triggerRef.current?.focus();
        return;
      }
      if (options.length === 0) return;
      const activeEl = document.activeElement as HTMLButtonElement | null;
      const focusedIndex = activeEl ? optionRefs.current.indexOf(activeEl) : -1;
      const selectedIndex = options.findIndex((o) => o.value === value);
      const currentIndex = focusedIndex >= 0 ? focusedIndex : selectedIndex;

      if (
        e.key === "ArrowDown" ||
        e.key === "ArrowUp" ||
        e.key === "Home" ||
        e.key === "End"
      ) {
        e.preventDefault();
        e.stopPropagation();
        let nextIndex = 0;
        if (e.key === "ArrowDown") {
          nextIndex =
            currentIndex < 0 ? 0 : (currentIndex + 1) % options.length;
        } else if (e.key === "ArrowUp") {
          nextIndex =
            currentIndex < 0
              ? options.length - 1
              : (currentIndex - 1 + options.length) % options.length;
        } else if (e.key === "Home") {
          nextIndex = 0;
        } else if (e.key === "End") {
          nextIndex = options.length - 1;
        }
        const nextEl = optionRefs.current[nextIndex];
        if (nextEl) {
          nextEl.focus({ preventScroll: true });
          nextEl.scrollIntoView({ block: "nearest" });
        }
        return;
      }

      if ((e.key === "Enter" || e.key === " ") && focusedIndex >= 0) {
        const chosen = options[focusedIndex];
        if (!chosen) return;
        e.preventDefault();
        e.stopPropagation();
        onChange(chosen.value);
        setOpen(false);
        triggerRef.current?.focus();
      }
    };
    const onResize = () => computePlacement();
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("resize", onResize);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("resize", onResize);
    };
  }, [open, options, value, onChange]);

  optionRefs.current.length = options.length;

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        role="combobox"
        aria-expanded={open}
        aria-haspopup="listbox"
        aria-label={ariaLabel}
        title={selected?.title}
        className={`dp-select-trigger dp-select-${size} ${
          open ? "open" : ""
        } ${className}`}
        onClick={(e) => {
          e.stopPropagation();
          setOpen((prev) => !prev);
        }}
        onKeyDown={(e) => {
          if (!open && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
            e.preventDefault();
            setOpen(true);
          }
        }}
      >
        <span className="dp-select-value">
          {selected?.leading}
          <span className="dp-select-label">{selected?.label ?? ""}</span>
          {selected?.trailing}
        </span>
        <IconChevronDown
          size={14}
          className={`dp-chevron ${open ? "rotated" : ""}`}
        />
      </button>

      {menuPresence.item && placement && (
        <OverlayPortal>
          <div
            className={`dp-select-backdrop${menuPresence.closing ? " is-closing" : ""}`}
            onClick={() => setOpen(false)}
          >
            <div
              role="listbox"
              aria-label={ariaLabel}
              className={`dp-select-menu dp-select-menu-${size} ${
                placement.flipUp ? "flip-up" : ""
              } ${align === "right" ? "align-right" : ""} ${
                menuPresence.closing ? "is-closing" : ""
              }`}
              style={{
                top: placement.top,
                bottom: placement.bottom,
                left: placement.left,
                width: placement.width,
              }}
              onClick={(e) => e.stopPropagation()}
            >
              {options.map((opt, index) => {
                const isSelected = opt.value === value;
                return (
                  <button
                    key={opt.value}
                    ref={(el) => {
                      optionRefs.current[index] = el;
                    }}
                    type="button"
                    role="option"
                    aria-selected={isSelected}
                    title={opt.title}
                    className={`dp-select-option ${
                      isSelected ? "selected" : ""
                    }`}
                    onClick={() => {
                      if (menuPresence.closing) return;
                      onChange(opt.value);
                      setOpen(false);
                      triggerRef.current?.focus();
                    }}
                  >
                    <span className="dp-select-option-main">
                      {opt.leading}
                      <span className="dp-select-option-label">{opt.label}</span>
                      {opt.trailing}
                      {opt.badge && (
                        <span className="dp-select-option-badge">
                          {opt.badge}
                        </span>
                      )}
                    </span>
                    {isSelected && (
                      <IconCheck size={14} className="dp-select-check" />
                    )}
                  </button>
                );
              })}
            </div>
          </div>
        </OverlayPortal>
      )}
    </>
  );
}
