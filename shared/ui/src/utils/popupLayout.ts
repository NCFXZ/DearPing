import type { PopupLayout, PopupShape } from "../types";
import { buildDynamicIslandPath, buildG3RoundedRectPath } from "./g3Squircle.ts";
import { buildReferenceNotchPath } from "./notchShape.ts";

/** Matches styles.css --island-safe-top-max; 158px content + 48px fits the 224px canvas. */
export const MAX_POPUP_TOP_INSET = 48;

function safeTopInset(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value)
    ? Math.max(0, Math.min(MAX_POPUP_TOP_INSET, value)) : 0;
}

export function normalizePopupLayout(value: unknown): PopupLayout {
  const fields = value && typeof value === "object" ? value as Record<string, unknown> : {};
  const shape = fields.shape;
  const resolvedShape = shape === "plain" || shape === "capsule" ? shape : "notch";
  const cameraHeight = resolvedShape === "plain" ? 0 : safeTopInset(fields.camera_height);
  const cameraWidth = typeof fields.camera_width === "number" && Number.isFinite(fields.camera_width)
    ? Math.max(0, fields.camera_width) : 0;
  return {
    shape: resolvedShape,
    top_inset: resolvedShape === "plain" ? 0 : safeTopInset(fields.top_inset),
    camera_width: resolvedShape === "plain" ? 0 : cameraWidth,
    camera_height: cameraHeight,
    camera_top: resolvedShape === "plain" ? 0 : Math.min(safeTopInset(fields.camera_top), MAX_POPUP_TOP_INSET - cameraHeight),
  };
}

/** Web-only development preview. Native geometry always comes from the host. */
export function previewPopupLayout(search: string, enabled: boolean): PopupLayout {
  const params = new URLSearchParams(search);
  return normalizePopupLayout({
    shape: enabled ? params.get("popup-shape") : undefined,
    top_inset: enabled ? Number(params.get("popup-inset")) : 0,
    camera_width: enabled ? Number(params.get("camera-width")) : 0,
    camera_height: enabled ? Number(params.get("camera-height")) : 0,
    camera_top: enabled ? Number(params.get("camera-top")) : 0,
  });
}

export function buildPopupShellPath(
  shape: PopupShape | "floating",
  centerX: number,
  width: number,
  height: number,
  radius: number,
  ear: number,
  floatingTop: number,
  topInset = 0,
  reference?: { top: number; bottom: number },
): string {
  if (height <= 0.5) return "";
  if (reference && (shape === "plain" || shape === "notch")) {
    return buildReferenceNotchPath(centerX, width, height + (shape === "notch" ? safeTopInset(topInset) : 0), reference.top, reference.bottom);
  }
  return shape === "notch" || shape === "plain"
    ? buildDynamicIslandPath(centerX, width, height + (shape === "notch" ? safeTopInset(topInset) : 0), radius, ear)
    : buildG3RoundedRectPath(width, height, radius, centerX - width / 2,
      floatingTop + (shape === "capsule" ? safeTopInset(topInset) : 0));
}

export interface CameraWingMetrics {
  maxWidth: number; gap: number; edge: number; maxHeight: number; minHeight: number; capsuleHeight: number;
  padding: number; avatar: number; leftGap: number; dot: number; rightGap: number; minText: number;
  radius: number; groupGap: number; plainGroupGap: number;
  topRadius: number; expandedTop: number; expandedBottom: number;
}
export interface CompactContentWidths { left: number; right: number }
export interface CameraWings {
  left: { x: number; y: number; width: number; height: number };
  right: { x: number; y: number; width: number; height: number };
}

/** All visual dimensions come from CSS :root tokens, including in production CSS. */
export function readCameraWingMetrics(style: { getPropertyValue(name: string): string }): CameraWingMetrics {
  const number = (name: string) => Number.parseFloat(style.getPropertyValue(name)) || 0;
  return { maxWidth: number("--island-camera-wing-max"),
    gap: number("--island-camera-gap"), edge: number("--island-camera-edge"),
    maxHeight: number("--island-camera-height"), capsuleHeight: number("--island-capsule-compact-height"), minHeight: number("--h-2xs"),
    padding: number("--sp-8"), avatar: number("--h-2xs"), leftGap: number("--sp-8"),
    dot: number("--sp-6"), rightGap: number("--sp-6"), minText: number("--sp-12"),
    radius: number("--island-compact-radius"), groupGap: number("--sp-10"), plainGroupGap: number("--island-plain-compact-group-gap"),
    topRadius: number("--island-compact-top-radius"), expandedTop: number("--island-expanded-top-radius"),
    expandedBottom: number("--island-expanded-bottom-radius") };
}

export function cameraWingLayout(layout: PopupLayout, stageWidth: number, metrics: CameraWingMetrics,
  content: CompactContentWidths): CameraWings | null {
  if (layout.shape === "plain" || layout.camera_width <= 0 || metrics.maxWidth <= 0) return null;
  const height = Math.min(layout.camera_height, metrics.maxHeight);
  const available = (stageWidth - layout.camera_width) / 2 - metrics.gap - metrics.edge;
  const leftMinimum = metrics.avatar + metrics.leftGap + metrics.minText + 2 * metrics.padding;
  const rightMinimum = metrics.dot + metrics.rightGap + metrics.minText + 2 * metrics.padding;
  const leftWidth = Math.min(metrics.maxWidth, content.left, available);
  const rightWidth = Math.min(metrics.maxWidth, content.right, available);
  if (height < metrics.minHeight || leftWidth < leftMinimum || rightWidth < rightMinimum) return null;
  const center = stageWidth / 2;
  const innerLeft = center - layout.camera_width / 2 - metrics.gap;
  const y = layout.camera_top + (layout.camera_height - height) / 2;
  return { left: { x: innerLeft - leftWidth, y, width: leftWidth, height },
    right: { x: center + layout.camera_width / 2 + metrics.gap, y, width: rightWidth, height } };
}

/** Absolute content origin: never add a floating capsule shell offset twice. */
export function cameraContentTop(layout: PopupLayout): number {
  return Math.max(layout.top_inset, layout.camera_top + layout.camera_height);
}

export function capsuleIslandGeometry(layout: PopupLayout, metrics: CameraWingMetrics): { top: number; height: number } {
  const height = Math.max(metrics.capsuleHeight, layout.camera_height);
  return { top: Math.max(0, layout.camera_top + (layout.camera_height - height) / 2), height };
}

export function capsuleCompactSize(metrics: CameraWingMetrics, content: CompactContentWidths): { w: number; h: number; r: number } {
  return { w: Math.min(metrics.maxWidth, content.left) + Math.min(metrics.maxWidth, content.right)
    - 2 * metrics.padding + metrics.groupGap, h: metrics.capsuleHeight, r: metrics.capsuleHeight / 2 };
}

export function plainCompactSize(metrics: CameraWingMetrics, content: CompactContentWidths): { w: number; h: number; r: number } {
  return { w: Math.min(metrics.maxWidth, content.left) + Math.min(metrics.maxWidth, content.right)
    - 2 * metrics.padding + metrics.plainGroupGap, h: metrics.maxHeight, r: metrics.radius };
}

/** Floating compact fallback when a camera leaves insufficient room for two usable wings. */
export function compactFallbackTop(layout: PopupLayout, floatingTop: number): number {
  return Math.max(layout.top_inset, layout.camera_top + layout.camera_height) + floatingTop;
}

/** A single silhouette joins the physical camera; only the content has two separate hit areas. */
export function buildCameraCompactPath(layout: PopupLayout, wings: CameraWings, progress: number, ear: number,
  hover = { width: 0, height: 0, stageWidth: 0 }, bottomRadius = 0): string {
  const p = Math.max(0, Math.min(1, progress));
  if (p <= 0) return "";
  const baseLeft = wings.left.x + wings.left.width * (1 - p);
  const baseRight = wings.right.x + wings.right.width * p;
  const safety = layout.shape === "notch" ? ear * p : 0;
  const growth = hover.stageWidth > 0 ? Math.max(0, Math.min(hover.width,
    2 * (baseLeft - safety), 2 * (hover.stageWidth - baseRight - safety))) : 0;
  const left = baseLeft - growth / 2, right = baseRight + growth / 2;
  const height = layout.camera_height * p + hover.height;
  return layout.shape === "notch"
    ? buildReferenceNotchPath((left + right) / 2, right - left, layout.camera_top + height, ear * p, bottomRadius || height / 2)
    : buildG3RoundedRectPath(right - left, height, height / 2, left,
      Math.max(0, layout.camera_top + (layout.camera_height - height) / 2));
}
