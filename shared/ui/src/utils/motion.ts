import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";

/**
 * 动效时长常量（毫秒）——必须与 styles.css `:root` 中的 `--dur-*` 保持一致。
 * 规范见根目录 `UI设计规范.md` §9「动效规范」。
 */
export const MOTION = {
  press: 120,
  hover: 150,
  exit: 160,
  enter: 220,
  move: 280,
} as const;

/**
 * 出场动画辅助：值变为空（null / false）后，继续保留上一次的值 `exitMs` 毫秒，
 * 期间 `closing = true`，供组件挂上 `.is-closing` 播放退出动画后再卸载。
 *
 * - 布尔开关：`const sheet = usePresence(open)` → `sheet.item` 非空即渲染。
 * - 带内容的浮层：`const banner = usePresence(toast)` → 退出时仍可读到旧内容。
 */
export function usePresence<T>(
  value: T | null | undefined | false,
  exitMs: number = MOTION.exit
): { item: T | null; closing: boolean } {
  const active = Boolean(value);
  const effectiveExitMs = prefersReducedMotion() ? 0 : exitMs;
  const [item, setItem] = useState<T | null>(active ? (value as T) : null);

  useEffect(() => {
    if (value) {
      setItem(value as T);
      return;
    }
    if (effectiveExitMs <= 0) {
      setItem(null);
      return;
    }
    const timer = window.setTimeout(() => setItem(null), effectiveExitMs);
    return () => window.clearTimeout(timer);
  }, [value, effectiveExitMs]);

  if (!active && effectiveExitMs <= 0) {
    return { item: null, closing: false };
  }

  return {
    item: active ? (value as T) : item,
    closing: !active && item !== null,
  };
}

export type PresenceState = "present" | "entering" | "leaving";

export interface PresenceEntry<T> {
  key: string;
  item: T;
  /**
   * present：静止；entering：挂载后新加入，弹入动画期间（--dur-move）挂 `.dp-item-pop`，
   * 结束后回到 present，避免列表重排时重复弹入；leaving：已移除，出场中（--dur-exit）
   */
  state: PresenceState;
  /** 进入当前 entering / leaving 状态的时间（performance.now） */
  since: number;
}

function mergePresence<T>(
  prev: PresenceEntry<T>[],
  items: readonly T[],
  getKey: (item: T) => string,
  effectiveExitMs: number,
  effectiveEnterMs: number
): PresenceEntry<T>[] {
  if (effectiveExitMs <= 0 && effectiveEnterMs <= 0) {
    return items.map((item) => ({ key: getKey(item), item, state: "present", since: 0 }));
  }
  const now = performance.now();
  const next: PresenceEntry<T>[] = items.map((item) => {
    const key = getKey(item);
    const old = prev.find((e) => e.key === key);
    if (old && old.state !== "leaving") return { ...old, item };
    return effectiveEnterMs <= 0
      ? { key, item, state: "present", since: 0 }
      : { key, item, state: "entering", since: now };
  });
  if (effectiveExitMs <= 0) return next;
  const kept = new Set(next.map((e) => e.key));
  prev.forEach((entry, index) => {
    if (kept.has(entry.key)) return;
    const leaving: PresenceEntry<T> =
      entry.state === "leaving" ? entry : { ...entry, state: "leaving", since: now };
    // 留在原先前一个条目之后，避免出场中的条目跳位
    let at = 0;
    for (let i = index - 1; i >= 0; i--) {
      const pos = next.findIndex((e) => e.key === prev[i].key);
      if (pos >= 0) {
        at = pos + 1;
        break;
      }
    }
    next.splice(at, 0, leaving);
  });
  return next;
}

/**
 * 列表版 usePresence：被移除的条目保留 `exitMs` 毫秒并标记 `leaving`（原位不动），
 * 挂载后新加入的条目在弹入期间标记 `entering`。
 */
export function usePresenceList<T>(
  items: readonly T[],
  getKey: (item: T) => string,
  exitMs: number = MOTION.exit,
  enterMs: number = MOTION.move
): PresenceEntry<T>[] {
  const reduced = prefersReducedMotion();
  const effectiveExitMs = reduced ? 0 : exitMs;
  const effectiveEnterMs = reduced ? 0 : enterMs;
  const signature = JSON.stringify(items.map(getKey));
  const [entries, setEntries] = useState<PresenceEntry<T>[]>(() =>
    items.map((item) => ({ key: getKey(item), item, state: "present", since: 0 }))
  );
  const [seen, setSeen] = useState(signature);
  if (seen !== signature) {
    // 渲染期同步合并：新条目与出场条目在同一帧生效，不闪一帧
    setSeen(signature);
    setEntries((prev) => mergePresence(prev, items, getKey, effectiveExitMs, effectiveEnterMs));
  }

  useEffect(() => {
    if (effectiveExitMs <= 0 && effectiveEnterMs <= 0) {
      if (entries.some((e) => e.state !== "present")) {
        setEntries((prev) =>
          prev
            .filter((e) => e.state !== "leaving")
            .map((e) => (e.state === "entering" ? { ...e, state: "present" } : e))
        );
      }
      return;
    }
    const durationOf = (e: PresenceEntry<T>) =>
      e.state === "leaving" ? effectiveExitMs : e.state === "entering" ? effectiveEnterMs : Infinity;
    const due = Math.min(...entries.map((e) => e.since + durationOf(e)));
    if (!Number.isFinite(due)) return;
    const timer = window.setTimeout(() => {
      const now = performance.now();
      const settled = (e: PresenceEntry<T>) => now - e.since >= durationOf(e) - 1;
      setEntries((prev) =>
        prev
          .filter((e) => e.state !== "leaving" || !settled(e))
          .map((e) => (e.state === "entering" && settled(e) ? { ...e, state: "present" } : e))
      );
    }, Math.max(0, due - performance.now()));
    return () => window.clearTimeout(timer);
  }, [entries, effectiveExitMs, effectiveEnterMs]);

  if (effectiveExitMs <= 0 && effectiveEnterMs <= 0) {
    return items.map((item) => ({ key: getKey(item), item, state: "present", since: 0 }));
  }

  // 键未变时条目数据仍可能更新（如暂停 / 改名）：在场条目始终取最新数据，出场条目保留最后一版
  const latest = new Map(items.map((item) => [getKey(item), item]));
  return entries.map((e) =>
    e.state !== "leaving" && latest.has(e.key) ? { ...e, item: latest.get(e.key)! } : e
  );
}

const FLIP_ID = "dp-flip";

export function prefersReducedMotion(): boolean {
  return typeof window !== "undefined" && (window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false);
}

function measureFlip(root: HTMLElement | null): Map<string, DOMRect> {
  const rects = new Map<string, DOMRect>();
  root?.querySelectorAll<HTMLElement>("[data-flip]").forEach((el) => {
    rects.set(el.dataset.flip!, el.getBoundingClientRect());
  });
  return rects;
}

function clearDetachedStyles(el: HTMLElement): void {
  el.style.position = "";
  el.style.left = "";
  el.style.top = "";
  el.style.width = "";
  el.style.height = "";
  el.style.margin = "";
  el.style.pointerEvents = "";
  el.style.zIndex = "";
  delete el.dataset.flipDetached;
}

/**
 * FLIP 位移补间：`trigger` 变化时，容器内带 `data-flip="<id>"` 的元素从变化前的屏幕位置
 * 以 --dur-move / --ease-spring 平滑移动到新位置。只动画 transform，结束后不残留。
 * 标记 `data-flip-leaving="true"` 的元素会在首帧原地脱离文档流，余下条目立刻平滑补位。
 * 变化前的位置在渲染期读取（此时 DOM 尚未更新，读到的就是屏幕上正在显示的位置）。
 */
export function useFlip(containerRef: RefObject<HTMLElement>, trigger: string) {
  const committed = useRef(trigger);
  const before = useRef<Map<string, DOMRect> | null>(null);
  if (committed.current !== trigger && typeof window !== "undefined") {
    before.current = measureFlip(containerRef.current);
  }

  useLayoutEffect(() => {
    committed.current = trigger;
    const prev = before.current;
    before.current = null;
    const root = containerRef.current;
    if (!prev || !root) return;

    const reduced = prefersReducedMotion();
    const nodes = Array.from(root.querySelectorAll<HTMLElement>("[data-flip]"));

    // 1. 将新进入 leaving 的条目原地脱离文档流；若先前脱离的条目在退出前重新回到列表中，恢复其流式布局
    let cr: DOMRect | null = null;
    const scrollLeft = root.scrollLeft;
    const scrollTop = root.scrollTop;
    for (const el of nodes) {
      if (el.dataset.flipLeaving === "true") {
        if (!reduced && !el.dataset.flipDetached) {
          const from = prev.get(el.dataset.flip!);
          if (from) {
            el.getAnimations?.().forEach((a) => a.id === FLIP_ID && a.cancel());
            if (!cr) cr = root.getBoundingClientRect();
            const left = from.left - cr.left - root.clientLeft + scrollLeft;
            const top = from.top - cr.top - root.clientTop + scrollTop;
            el.style.position = "absolute";
            el.style.left = `${left}px`;
            el.style.top = `${top}px`;
            el.style.width = `${from.width}px`;
            el.style.height = `${from.height}px`;
            el.style.margin = "0";
            el.style.pointerEvents = "none";
            el.style.zIndex = "0";
            el.dataset.flipDetached = "true";
          }
        }
      } else if (el.dataset.flipDetached) {
        clearDetachedStyles(el);
      }
    }

    if (reduced) return;

    // 2. 打断其余条目的上一段补间，再一次性读取新布局位置并启动 FLIP
    const active: { el: HTMLElement; from: DOMRect }[] = [];
    for (const el of nodes) {
      if (el.dataset.flipLeaving === "true") continue;
      const from = prev.get(el.dataset.flip!);
      if (!from) continue;
      el.getAnimations?.().forEach((a) => a.id === FLIP_ID && a.cancel());
      active.push({ el, from });
    }
    if (active.length === 0) return;

    const moves: { el: HTMLElement; dx: number; dy: number }[] = [];
    for (const { el, from } of active) {
      const to = el.getBoundingClientRect();
      const dx = from.left - to.left;
      const dy = from.top - to.top;
      if (Math.abs(dx) >= 0.5 || Math.abs(dy) >= 0.5) {
        moves.push({ el, dx, dy });
      }
    }
    if (moves.length === 0) return;

    const easing =
      getComputedStyle(root).getPropertyValue("--ease-spring").trim() || "ease-out";
    for (const { el, dx, dy } of moves) {
      el.animate(
        [{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "none" }],
        { duration: MOTION.move, easing, id: FLIP_ID }
      );
    }
  }, [trigger, containerRef]);
}
