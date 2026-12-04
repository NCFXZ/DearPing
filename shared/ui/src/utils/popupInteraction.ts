import type { NotificationRef, PopupPointer } from "../types.ts";

export function samePopupNotification(a: NotificationRef | null, b: NotificationRef | null): boolean {
  return !!a && !!b && a.id === b.id && (a.occurrence_key ?? null) === (b.occurrence_key ?? null);
}

/** The selected replacement takes precedence while the old card is fading. */
export function popupActionStillApplies(expected: NotificationRef, visible: NotificationRef | null, replacement?: NotificationRef): boolean {
  return samePopupNotification(expected, replacement ?? visible);
}

export type PopupExpansionSource = "auto" | "click" | "hover" | null;
export interface PopupInteraction {
  expanded: boolean;
  source: PopupExpansionSource;
  hovered: boolean;
}
export type PopupInteractionEvent =
  | { type: "show"; autoExpand: boolean }
  | { type: "enter" | "leave" | "hover-open" | "hover-close" | "click" | "collapse" };

export function transitionPopupInteraction(
  state: PopupInteraction, event: PopupInteractionEvent, blocked = false, macReference = false,
): PopupInteraction {
  if (event.type === "show") return { expanded: event.autoExpand, source: event.autoExpand ? "auto" : null, hovered: false };
  if (event.type === "enter") return state.hovered ? state : { ...state, hovered: true };
  if (event.type === "leave") return state.hovered ? { ...state, hovered: false } : state;
  if (blocked) return state;
  if (event.type === "click") {
    if (state.source === "click") return state;
    // Explicit expansion is idempotent. Mac pointer exits affect the peek only;
    // an expanded notification stays until an outside click or an action.
    if (macReference && !state.expanded) return { expanded: true, source: "click", hovered: state.hovered };
    return { ...state, expanded: true, source: "click" };
  }
  if (event.type === "hover-open" && !macReference && state.hovered && !state.expanded) return { ...state, expanded: true, source: "hover" };
  if ((event.type === "collapse" && (state.expanded || state.hovered))
    || (event.type === "hover-close" && !macReference && state.expanded && !state.hovered && state.source === "hover")) {
    return { expanded: false, source: null, hovered: false };
  }
  return state;
}

export function popupHoverState(state: PopupInteraction): "idle" | "preview" | "expanded" {
  return state.expanded ? state.source === "hover" ? "expanded" : "idle" : state.hovered ? "preview" : "idle";
}

export interface PopupInteractionMetrics { openDelay: number; closeDelay: number; growWidth: number; growHeight: number }
export interface PopupSpring { stiffness: number; damping: number }
export function popupSpring(responseMs: number, dampingFraction: number): PopupSpring | null {
  if (!Number.isFinite(responseMs) || responseMs <= 0 || !Number.isFinite(dampingFraction) || dampingFraction < 0) return null;
  const omega = 2 * Math.PI / (responseMs / 1000);
  return { stiffness: omega * omega, damping: 2 * dampingFraction * omega };
}

export function readPopupSpringMetrics(style: { getPropertyValue(name: string): string }) {
  const read = (kind: string) => {
    const match = /^([\d.]+)(ms|s)$/.exec(style.getPropertyValue(`--island-spring-${kind}-response`).trim());
    const response = match ? Number(match[1]) * (match[2] === "s" ? 1000 : 1) : 0;
    return popupSpring(response, Number.parseFloat(style.getPropertyValue(`--island-spring-${kind}-damping`)));
  };
  return { interaction: read("interaction"), open: read("open"), close: read("close"), swap: read("swap") };
}
export function readPopupInteractionMetrics(style: { getPropertyValue(name: string): string }, macReference = false): PopupInteractionMetrics {
  const size = (name: string) => Math.max(0, Number.parseFloat(style.getPropertyValue(name)) || 0);
  const time = (name: string) => {
    const match = /^([\d.]+)(ms|s)$/.exec(style.getPropertyValue(name).trim());
    return match && Number.isFinite(Number(match[1])) ? Math.max(0, Number(match[1]) * (match[2] === "s" ? 1000 : 1)) : 0;
  };
  return { openDelay: time("--island-hover-open-delay"), closeDelay: time("--island-hover-close-delay"),
    growWidth: size(macReference ? "--island-macos-hover-grow-x" : "--island-hover-grow-x"),
    growHeight: size(macReference ? "--island-macos-hover-grow-y" : "--island-hover-grow-y") };
}


/** Native samples use canvas coordinates; transparent window margins never hover. */
export function popupPointerIsOver(pointer: PopupPointer, contains: (x: number, y: number) => boolean): boolean {
  return Boolean(pointer.inside_window) && Number.isFinite(pointer.x) && Number.isFinite(pointer.y)
    && contains(pointer.x, pointer.y);
}


export function popupClickAction(mode: "compact" | "expanded" | "closing", inside: boolean): PopupInteractionEvent | null {
  return mode === "compact" && inside ? { type: "click" }
    : mode === "expanded" && !inside ? { type: "collapse" } : null;
}
