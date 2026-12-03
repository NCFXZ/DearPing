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
  className = "",
}: SelectDropdownProps<T>): React.ReactElement {
  const [open, setOpen] = useState(false);
  const [placement, setPlacement] = useState<MenuPlacement | null>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuPresence = usePresence(open);

  const selected = options.find((o) => o.value === value) ?? options[0];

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
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [open]);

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
            className="dp-select-backdrop"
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
              {options.map((opt) => {
                const isSelected = opt.value === value;
                return (
                  <button
                    key={opt.value}
                    type="button"
                    role="option"
                    aria-selected={isSelected}
                    title={opt.title}
                    className={`dp-select-option ${
                      isSelected ? "selected" : ""
                    }`}
                    onClick={() => {
                      onChange(opt.value);
                      setOpen(false);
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
