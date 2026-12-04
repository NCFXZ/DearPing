import type { PopupLayout } from "../types";
import { cameraContentTop, capsuleIslandGeometry, type CameraWingMetrics, type CameraWings } from "./popupLayout.ts";

export interface MacPopupFrame { left: number; top: number; width: number; height: number; topRadius: number; bottomRadius: number }
export interface MacPopupFrames { origin: MacPopupFrame; closed: MacPopupFrame; open: MacPopupFrame; rounded: boolean }
export interface MacPopupPose { frame: MacPopupFrame; expanded: number; presence: number; preview: number }
export interface MacPopupSpringVar { pos: number; vel: number }
export interface MacPopupSpringPose {
  left: MacPopupSpringVar;
  top: MacPopupSpringVar;
  width: MacPopupSpringVar;
  height: MacPopupSpringVar;
  topRadius: MacPopupSpringVar;
  bottomRadius: MacPopupSpringVar;
  expanded: MacPopupSpringVar;
  presence: MacPopupSpringVar;
  preview: MacPopupSpringVar;
}

/** Exact unit-mass spring step: a delayed rAF must advance the elapsed time,
 * rather than discard everything beyond a nominal frame budget. */
export function advanceMacPopupSpring(state: { pos: number; vel: number }, target: number,
  stiffness: number, damping: number, elapsed: number): void {
  if (!(elapsed > 0) || !Number.isFinite(elapsed)) return;
  const displacement = state.pos - target, velocity = state.vel, decay = damping / 2;
  const discriminant = decay * decay - stiffness;
  const critical = Math.abs(discriminant) <= Number.EPSILON * Math.max(stiffness, decay * decay) * 16;
  let next: number, speed: number;
  if (critical) {
    const envelope = Math.exp(-decay * elapsed), slope = velocity + decay * displacement;
    next = envelope * (displacement + slope * elapsed);
    speed = envelope * (velocity - decay * slope * elapsed);
  } else if (discriminant < 0) {
    const frequency = Math.sqrt(-discriminant), phase = frequency * elapsed;
    const envelope = Math.exp(-decay * elapsed), sine = Math.sin(phase), cosine = Math.cos(phase);
    next = envelope * (displacement * cosine + (velocity + decay * displacement) / frequency * sine);
    speed = envelope * (velocity * cosine - (decay * velocity + stiffness * displacement) / frequency * sine);
  } else {
    const root = Math.sqrt(discriminant), slow = -decay + root, fast = -decay - root;
    const a = (velocity - fast * displacement) / (slow - fast), b = displacement - a;
    const slowTerm = a * Math.exp(slow * elapsed), fastTerm = b * Math.exp(fast * elapsed);
    next = slowTerm + fastTerm;
    speed = slow * slowTerm + fast * fastTerm;
  }
  state.pos = target + next;
  state.vel = speed;
}

export function createMacPopupSpringPose(pose: MacPopupPose): MacPopupSpringPose {
  return {
    left: { pos: pose.frame.left, vel: 0 },
    top: { pos: pose.frame.top, vel: 0 },
    width: { pos: pose.frame.width, vel: 0 },
    height: { pos: pose.frame.height, vel: 0 },
    topRadius: { pos: pose.frame.topRadius, vel: 0 },
    bottomRadius: { pos: pose.frame.bottomRadius, vel: 0 },
    expanded: { pos: pose.expanded, vel: 0 },
    presence: { pos: pose.presence, vel: 0 },
    preview: { pos: pose.preview, vel: 0 },
  };
}

/** Shared-parameter multi-axis spring: identical to one scalar flight from rest,
 * while preserving continuous per-axis velocity whenever interrupted mid-flight. */
export function advanceMacPopupSpringPose(state: MacPopupSpringPose, goal: MacPopupPose,
  stiffness: number, damping: number, elapsed: number): void {
  advanceMacPopupSpring(state.left, goal.frame.left, stiffness, damping, elapsed);
  advanceMacPopupSpring(state.top, goal.frame.top, stiffness, damping, elapsed);
  advanceMacPopupSpring(state.width, goal.frame.width, stiffness, damping, elapsed);
  advanceMacPopupSpring(state.height, goal.frame.height, stiffness, damping, elapsed);
  advanceMacPopupSpring(state.topRadius, goal.frame.topRadius, stiffness, damping, elapsed);
  advanceMacPopupSpring(state.bottomRadius, goal.frame.bottomRadius, stiffness, damping, elapsed);
  advanceMacPopupSpring(state.expanded, goal.expanded, stiffness, damping, elapsed);
  advanceMacPopupSpring(state.presence, goal.presence, stiffness, damping, elapsed);
  advanceMacPopupSpring(state.preview, goal.preview, stiffness, damping, elapsed);
}

export function snapMacPopupSpringPose(state: MacPopupSpringPose, goal: MacPopupPose): void {
  state.left.pos = goal.frame.left; state.left.vel = 0;
  state.top.pos = goal.frame.top; state.top.vel = 0;
  state.width.pos = goal.frame.width; state.width.vel = 0;
  state.height.pos = goal.frame.height; state.height.vel = 0;
  state.topRadius.pos = goal.frame.topRadius; state.topRadius.vel = 0;
  state.bottomRadius.pos = goal.frame.bottomRadius; state.bottomRadius.vel = 0;
  state.expanded.pos = goal.expanded; state.expanded.vel = 0;
  state.presence.pos = goal.presence; state.presence.vel = 0;
  state.preview.pos = goal.preview; state.preview.vel = 0;
}

export function applyMacPopupSpringImpulse(state: MacPopupSpringPose,
  impulse: Partial<Record<keyof MacPopupSpringPose, number>>): void {
  for (const key of Object.keys(impulse) as (keyof MacPopupSpringPose)[]) {
    const delta = impulse[key];
    if (typeof delta === "number" && Number.isFinite(delta)) state[key].vel += delta;
  }
}

export function poseFromMacPopupSpring(state: MacPopupSpringPose, rounded = false): MacPopupPose {
  const width = Math.max(0, state.width.pos);
  const height = Math.max(0, state.height.pos);
  const top = Math.max(0, state.top.pos);
  const topRadius = Math.max(0, state.topRadius.pos);
  const rawBottom = Math.max(0, state.bottomRadius.pos);
  const bottomRadius = rounded && height > 0 ? Math.min(height / 2, rawBottom) : rawBottom;
  return {
    frame: { left: state.left.pos, top, width, height, topRadius, bottomRadius },
    expanded: Math.max(0, state.expanded.pos),
    presence: Math.max(0, state.presence.pos),
    preview: Math.max(0, state.preview.pos),
  };
}

/** Physical pixel-error settle criterion: avoids waiting hundreds of invisible
 * sub-pixel milliseconds on critically damped closing tails or small retargets. */
export function macPopupSpringSettled(state: MacPopupSpringPose, goal: MacPopupPose, closing = false): boolean {
  const pxPos = closing ? 0.35 : 0.25;
  const pxVel = closing ? 4 : 2.5;
  const unitPos = closing ? 0.004 : 0.002;
  const unitVel = closing ? 0.04 : 0.02;
  const ok = (v: MacPopupSpringVar, target: number, p: number, s: number) =>
    Math.abs(v.pos - target) <= p && Math.abs(v.vel) <= s;
  return ok(state.left, goal.frame.left, pxPos, pxVel)
    && ok(state.top, goal.frame.top, pxPos, pxVel)
    && ok(state.width, goal.frame.width, pxPos, pxVel)
    && ok(state.height, goal.frame.height, pxPos, pxVel)
    && ok(state.topRadius, goal.frame.topRadius, pxPos, pxVel)
    && ok(state.bottomRadius, goal.frame.bottomRadius, pxPos, pxVel)
    && ok(state.expanded, goal.expanded, unitPos, unitVel)
    && ok(state.presence, goal.presence, unitPos, unitVel)
    && ok(state.preview, goal.preview, unitPos, unitVel);
}

/** Gentle inward pinch target for compact in-place notification swap across all
 * three display shapes, strictly preserving coverage of the physical camera. */
export function macPopupPinchFrame(frames: MacPopupFrames, layout: PopupLayout): MacPopupFrame {
  const closed = frames.closed;
  if (layout.camera_width > 0) {
    const camLeft = frames.origin.left;
    const camRight = frames.origin.left + frames.origin.width;
    const closedRight = closed.left + closed.width;
    if (closed.left <= camLeft && closedRight >= camRight) {
      const pullLeft = Math.min(18, (camLeft - closed.left) * 0.28);
      const pullRight = Math.min(18, (closedRight - camRight) * 0.28);
      return {
        ...closed,
        left: closed.left + pullLeft,
        width: Math.max(layout.camera_width, closed.width - pullLeft - pullRight),
      };
    }
  }
  const dw = Math.min(34, closed.width * 0.14);
  const dh = Math.min(2, Math.max(0, closed.height - 24));
  const nextHeight = closed.height - dh;
  return {
    ...closed,
    left: closed.left + dw / 2,
    top: frames.rounded ? Math.max(0, closed.top + dh / 2) : closed.top,
    width: Math.max(24, closed.width - dw),
    height: nextHeight,
    bottomRadius: frames.rounded ? nextHeight / 2 : Math.max(0, closed.bottomRadius - 1),
  };
}

export function macPopupCompactWingShift(progress: number, maxShiftPx: number): number {
  const p = Math.max(0, Math.min(1, progress));
  return (1 - p) * Math.max(0, maxShiftPx);
}

/** Arrival, retargeting and departure each have one physical frame track. */
export function macPopupPoseAt(from: MacPopupPose, to: MacPopupPose, progress: number): MacPopupPose {
  const p = Math.max(0, progress), mix = (a: number, b: number) => a + (b - a) * p;
  return { frame: macPopupLifecycleFrame(to.frame, from.frame, p),
    expanded: mix(from.expanded, to.expanded), presence: mix(from.presence, to.presence), preview: mix(from.preview, to.preview) };
}

export function sameMacPopupPose(a: MacPopupPose, b: MacPopupPose): boolean {
  return a.expanded === b.expanded && a.presence === b.presence && a.preview === b.preview
    && (Object.keys(a.frame) as (keyof MacPopupFrame)[]).every(key => a.frame[key] === b.frame[key]);
}

/** Geometry and shadow share continuous progress, while the black fill stays opaque. */
export function macPopupShadow(pose: MacPopupPose): number {
  const clamp = (value: number) => Math.max(0, Math.min(1, value));
  return Math.max(clamp(pose.expanded), clamp(pose.preview)) * clamp(pose.presence);
}

export function macPopupFrames(layout: PopupLayout, compact: { w: number; h: number; r: number },
  wings: CameraWings | null, metrics: CameraWingMetrics, stageWidth: number,
  openWidth: number, contentHeight: number, floatingTop: number, openRadius: number): MacPopupFrames {
  const camera = layout.camera_width > 0;
  const capsule = capsuleIslandGeometry(layout, metrics);
  const closedTop = wings ? layout.shape === "notch" ? 0 : capsule.top
    : camera ? Math.max(layout.top_inset, layout.camera_top + layout.camera_height) + floatingTop
    : layout.shape === "capsule" ? layout.top_inset + floatingTop : 0;
  const closedWidth = wings ? wings.right.x + wings.right.width - wings.left.x : compact.w;
  const openTop = layout.shape === "capsule" ? camera ? capsule.top : floatingTop : 0;
  const contentTop = camera ? cameraContentTop(layout) : layout.shape === "plain" ? 0 : openTop + layout.top_inset;
  const closedHeight = wings ? layout.shape === "capsule" ? capsule.height : layout.camera_height + layout.camera_top : compact.h;
  return {
    rounded: layout.shape === "capsule",
    origin: { left: (stageWidth - layout.camera_width) / 2, top: camera ? layout.camera_top : 0,
      width: layout.camera_width, height: camera ? layout.camera_height : 0, topRadius: 0,
      bottomRadius: layout.shape === "capsule" ? layout.camera_height / 2 : Math.min(metrics.radius, layout.camera_height / 2) },
    closed: { left: wings ? wings.left.x : (stageWidth - compact.w) / 2, top: closedTop,
      width: closedWidth, height: closedHeight, topRadius: metrics.topRadius,
      bottomRadius: layout.shape === "capsule" ? closedHeight / 2 : metrics.radius },
    open: { left: (stageWidth - openWidth) / 2,
      top: openTop,
      width: openWidth, height: contentHeight + Math.max(0, contentTop - openTop),
      topRadius: metrics.expandedTop, bottomRadius: layout.shape === "capsule" ? openRadius : metrics.expandedBottom },
  };
}

/** One spring sample interpolates the complete physical frame and both corner radii. */
export function macPopupFrameAt(frames: MacPopupFrames, progress: number,
  preview: { progress: number; width: number; height: number; stageWidth: number; maxWidthRatio?: number }
    = { progress: 0, width: 0, height: 0, stageWidth: 0 }): MacPopupFrame {
  const p = Math.max(0, progress);
  const mix = (a: number, b: number) => a + (b - a) * p;
  const frame = { left: mix(frames.closed.left, frames.open.left), top: mix(frames.closed.top, frames.open.top),
    width: mix(frames.closed.width, frames.open.width), height: mix(frames.closed.height, frames.open.height),
    topRadius: mix(frames.closed.topRadius, frames.open.topRadius),
    bottomRadius: mix(frames.closed.bottomRadius, frames.open.bottomRadius) };
  const peek = Math.max(0, preview.progress) * Math.max(0, 1 - p);
  const safety = frames.rounded ? 0 : frame.topRadius;
  const growth = Math.max(0, Math.min(Math.min(preview.width, frames.closed.width * (preview.maxWidthRatio ?? 1)) * peek, 2 * (frame.left - safety),
    preview.stageWidth > 0 ? 2 * (preview.stageWidth - frame.left - frame.width - safety) : 0));
  const vertical = preview.height * peek;
  return { ...frame, left: frame.left - growth / 2, width: frame.width + growth, height: frame.height + vertical,
    top: frames.rounded ? Math.max(0, frame.top - vertical / 2) : frame.top,
    bottomRadius: frame.bottomRadius + (frames.rounded ? vertical / 2 : 0) };
}

/** Arrival and dismissal interpolate directly between the physical camera and one
 * current presentation. Dismissal never routes through the compact endpoint. */
export function macPopupLifecycleFrame(frame: MacPopupFrame, origin: MacPopupFrame, presence: number): MacPopupFrame {
  const p = Math.max(0, presence);
  const mix = (a: number, b: number) => a + (b - a) * p;
  return { left: mix(origin.left, frame.left), top: mix(origin.top, frame.top),
    width: mix(origin.width, frame.width), height: mix(origin.height, frame.height),
    topRadius: mix(origin.topRadius, frame.topRadius), bottomRadius: mix(origin.bottomRadius, frame.bottomRadius) };
}

/** A shrinking black shell remains opaque; only its contents fade with presence. */
export function macPopupOpacity(initialized: boolean, presence: number, exitOpacity = 1): { shell: number; content: number } {
  const clamp = (value: number) => Math.max(0, Math.min(1, value));
  return { shell: initialized ? 1 : 0, content: initialized ? clamp(presence) * clamp(exitOpacity) : 0 };
}

/** Content layers hand over without crossfading: opening hides compact labels
 * immediately; collapsing reveals them smoothly only after the full content is gone. */
export function macPopupCompactOpacity(mode: "compact" | "expanded" | "closing",
  content: number, contentOpacity: number, compactReveal = 1): number {
  return mode === "compact" && content <= 0
    ? Math.max(0, Math.min(1, contentOpacity)) * Math.max(0, Math.min(1, compactReveal)) : 0;
}

/** Intrinsic rows only: Home is 100%-height and must never feed this calculation. */
export function macPopupContentHeight(avatarHeight: number, bodyHeight: number, paddingTop: number, paddingBottom: number): number {
  return Math.ceil(Math.max(0, avatarHeight, bodyHeight) + Math.max(0, paddingTop) + Math.max(0, paddingBottom));
}

/** Camera-safe contents fade/scale in place; plain Macs retain the reference top move. */
export function macPopupContentOffset(layout: PopupLayout, height: number, opening: boolean, content: number): number {
  const offset = opening && layout.camera_width <= 0 ? -height * (1 - Math.max(0, Math.min(1, content))) : 0;
  return offset || 0;
}

/** Independent 350ms non-bouncing content transition, with its endpoints normalized exactly. */
export function referenceSmoothProgress(elapsed: number, duration: number): number {
  if (duration <= 0 || elapsed >= duration) return 1;
  if (elapsed <= 0) return 0;
  const t = elapsed / duration, omega = 2 * Math.PI;
  return (1 - (1 + omega * t) * Math.exp(-omega * t)) / (1 - (1 + omega) * Math.exp(-omega));
}
