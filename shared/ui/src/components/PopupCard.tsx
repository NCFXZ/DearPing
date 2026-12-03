import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, isTauriRuntime } from "../api";
import { I18nProvider, resolveLanguage, useI18n } from "../i18n";
import type { PopupPayload, ResolvedLanguage } from "../types";
import { buildDynamicIslandPath } from "../utils/g3Squircle";
import { usePresence } from "../utils/motion";
import { subscribeWithInitial } from "../utils/subscribeWithInitial";
import { AvatarFigure } from "./AvatarFigure";
import { CharacterAvatar } from "./Avatars";
import { IconCheck, IconChevronDown, IconClock } from "./Icons";

const STAGE_W = 520;
const STAGE_H = 224;
const CENTER_X = STAGE_W / 2;

const EXPANDED_SHORT = { w: 398, h: 124, r: 30, ear: 14 };
const EXPANDED_TWO_LINE = { w: 398, h: 142, r: 30, ear: 14 };
const EXPANDED_OVERFLOW = { w: 398, h: 158, r: 30, ear: 14 };
const COMPACT = { w: 276, h: 46, r: 22, ear: 10 };
const SEED = { w: 120, h: 20, r: 12, ear: 7 };
const COLLAPSED = { w: 102, h: 0, r: 6, ear: 2 };

/** 「稍后」时长菜单可选项（分钟）；主按钮固定为 10 分钟。后端限制 1–120 分钟。 */
const SNOOZE_OPTIONS = [5, 15, 30, 60, 120] as const;
/** 菜单高度 = 选项数 × 28 + 上下内边距 4×2 + 描边 2 */
const SNOOZE_MENU_H = SNOOZE_OPTIONS.length * 28 + 10;
const SNOOZE_MENU_EDGE = 10;

type IslandMode = "compact" | "expanded" | "closing";
type ScrollFadeState = "none" | "bottom" | "both" | "top";

interface SpringVar {
  pos: number;
  vel: number;
}

function stepSpring(
  s: SpringVar,
  target: number,
  stiffness: number,
  damping: number,
  dt: number
): void {
  const force = -stiffness * (s.pos - target);
  const damper = -damping * s.vel;
  s.vel += (force + damper) * dt;
  s.pos += s.vel * dt;
}

function clamp01(v: number): number {
  return Math.max(0, Math.min(1, v));
}

function smoothstep(v: number, edge0: number, edge1: number): number {
  const t = clamp01((v - edge0) / (edge1 - edge0));
  return t * t * (3 - 2 * t);
}

function applyOpticalBlur(el: HTMLElement, blurPx: number): void {
  if (blurPx <= 0.08) {
    if (el.style.filter !== "none") {
      el.style.filter = "none";
    }
  } else {
    el.style.filter = `blur(${blurPx.toFixed(2)}px)`;
  }
}

export const PopupCard: React.FC = () => {
  const [lang, setLang] = useState<ResolvedLanguage>(() => resolveLanguage("auto"));

  useEffect(() => {
    return subscribeWithInitial([api.onStateChanged], api.getAppState,
      s => setLang(resolveLanguage(s.preferences?.language)));
  }, []);

  return (
    <I18nProvider language={lang}>
      <PopupCardInner />
    </I18nProvider>
  );
};

const PopupCardInner: React.FC = () => {
  const { t, localizePopupHeader, formatPopupRelativeTime } = useI18n();
  const [payload, setPayload] = useState<PopupPayload | null>(null);
  const [animKey, setAnimKey] = useState(0);
  const [swapKey, setSwapKey] = useState(0);
  const [islandMode, setIslandMode] = useState<IslandMode>("compact");
  const [nowTick, setNowTick] = useState(() => Date.now());
  const [actionPending, setActionPending] = useState(false);
  const [actionFailed, setActionFailed] = useState(false);
  const actionPendingRef = useRef(false);
  const [expandedHeight, setExpandedHeight] = useState<number>(EXPANDED_SHORT.h);
  const [isOverflowMsg, setIsOverflowMsg] = useState(false);
  const [scrollFade, setScrollFade] = useState<ScrollFadeState>("none");
  const [snoozeMenu, setSnoozeMenu] = useState<{ top: number; right: number } | null>(
    null
  );
  const snoozeMenuPresence = usePresence(snoozeMenu);
  const snoozeSplitRef = useRef<HTMLDivElement>(null);
  const snoozeMenuRef = useRef<HTMLDivElement>(null);

  // Direct DOM refs so 60/120fps spring physics & optical morph blur run with ZERO React re-renders per frame
  const stageRef = useRef<HTMLDivElement>(null);
  const svgShellRef = useRef<SVGSVGElement>(null);
  const fillPathRef = useRef<SVGPathElement>(null);
  const rimPathRef = useRef<SVGPathElement>(null);
  const clipPathRef = useRef<SVGPathElement>(null);
  const ambientShadowRef = useRef<HTMLDivElement>(null);
  const contactShadowRef = useRef<HTMLDivElement>(null);
  const compactRef = useRef<HTMLDivElement>(null);
  const avatarRef = useRef<HTMLDivElement>(null);
  const textRef = useRef<HTMLDivElement>(null);
  const actionsRef = useRef<HTMLDivElement>(null);
  const msgScrollRef = useRef<HTMLDivElement>(null);
  const msgMeasureRef = useRef<HTMLDivElement>(null);

  const modeRef = useRef<IslandMode>("closing");
  const expandedHRef = useRef<number>(EXPANDED_SHORT.h);
  const startedCompactRef = useRef<boolean>(false);
  const hasExpandedRef = useRef<boolean>(false);
  const lastAnimKeyRef = useRef<number>(0);
  const activeIdRef = useRef<string | null>(null);
  const springsRef = useRef({
    w: { pos: SEED.w, vel: 0 } as SpringVar,
    h: { pos: SEED.h, vel: 0 } as SpringVar,
    r: { pos: SEED.r, vel: 0 } as SpringVar,
    ear: { pos: SEED.ear, vel: 0 } as SpringVar,
  });

  // 好友请求 / 已同意：本地化文案，动作分别为「稍后 + 同意」与「知道啦」，无稍后时长
  const friendRequest = payload?.source_kind === "contact_request";
  const friendNotice = friendRequest || payload?.source_kind === "contact_accepted";
  const messageText = !payload
    ? ""
    : friendRequest
    ? t.friends.popupRequest(payload.sender_name, payload.relation ?? "friend")
    : friendNotice
    ? t.friends.popupAccepted(payload.sender_name)
    : payload.message;

  // Live relative timestamp refresh every 30s while popup stays on screen
  useEffect(() => {
    if (!payload) return;
    setNowTick(Date.now());
    const timer = window.setInterval(() => setNowTick(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, [payload?.id]);

  // Measure message line height to choose 1-line (124px), 2-line (136px), or >2-line 2.5-line soft-fade scroll (150px)
  useLayoutEffect(() => {
    const measure = msgMeasureRef.current;
    const scroller = msgScrollRef.current;
    if (!payload || !measure) {
      setIsOverflowMsg(false);
      setScrollFade("none");
      expandedHRef.current = EXPANDED_SHORT.h;
      setExpandedHeight(EXPANDED_SHORT.h);
      return;
    }

    const fullH = measure.scrollHeight;
    let targetH = EXPANDED_SHORT.h;
    let overflow = false;
    if (fullH > 50) {
      // Exceeds 2 lines (24px * 2 = 48px) -> show 2.5 lines (60px) with graceful fade mask + scroll
      targetH = EXPANDED_OVERFLOW.h;
      overflow = true;
    } else if (fullH > 28) {
      targetH = EXPANDED_TWO_LINE.h;
      overflow = false;
    }

    expandedHRef.current = targetH;
    setExpandedHeight(targetH);
    setIsOverflowMsg(overflow);

    if (scroller) {
      scroller.scrollTop = 0;
    }
    setScrollFade(overflow ? "bottom" : "none");
  }, [payload?.id, messageText]);

  const updateScrollMask = () => {
    const el = msgScrollRef.current;
    if (!el || !isOverflowMsg) {
      setScrollFade("none");
      return;
    }
    const maxScroll = el.scrollHeight - el.clientHeight;
    if (maxScroll <= 2) {
      setScrollFade("none");
      return;
    }
    const atTop = el.scrollTop <= 2;
    const atBottom = el.scrollTop >= maxScroll - 2;
    if (atTop) {
      setScrollFade("bottom");
    } else if (atBottom) {
      setScrollFade("top");
    } else {
      setScrollFade("both");
    }
  };

  // Directly applies geometry + GPU transforms + Apple-style morph optical blur to DOM refs
  const applyFrameToDom = (
    w: number,
    h: number,
    r: number,
    ear: number,
    shellOpacity: number,
    mode: IslandMode,
    speedNorm: number
  ) => {
    const isClosing = mode === "closing";
    const expH = expandedHRef.current;
    const pathD = buildDynamicIslandPath(CENTER_X, w, h, r, ear, 0.6);

    if (fillPathRef.current) fillPathRef.current.setAttribute("d", pathD);
    if (rimPathRef.current) {
      rimPathRef.current.setAttribute("d", pathD);
      // Subtle specular rim boost during high-velocity morph
      rimPathRef.current.style.opacity = String(
        Math.min(1, 0.8 + speedNorm * 0.35)
      );
    }
    if (clipPathRef.current) clipPathRef.current.setAttribute("d", pathD);
    if (svgShellRef.current) {
      svgShellRef.current.style.opacity = String(shellOpacity);
    }

    // Pure GPU-composited multi-layer Apple shadow scaling
    const sx = clamp01(w / EXPANDED_SHORT.w);
    const sy = clamp01(h / expH);
    const shadowAlpha = shellOpacity * Math.min(1, sy * 1.35);

    if (ambientShadowRef.current) {
      ambientShadowRef.current.style.opacity = String(shadowAlpha);
      ambientShadowRef.current.style.transform = `translate3d(-50%, ${
        h * 0.16
      }px, 0) scale3d(${Math.max(0.28, sx)}, ${Math.max(0.18, sy)}, 1)`;
    }
    if (contactShadowRef.current) {
      contactShadowRef.current.style.opacity = String(shadowAlpha * 0.9);
      contactShadowRef.current.style.transform = `translate3d(-50%, ${
        h * 0.08
      }px, 0) scale3d(${Math.max(0.3, sx)}, ${Math.max(0.18, sy)}, 1)`;
    }

    // Compact pill layer choreography + transient optical morph blur
    const wCompact = clamp01((w - SEED.w) / (COMPACT.w - SEED.w));
    const hCompact = clamp01((h - SEED.h) / (COMPACT.h - SEED.h));
    const compactIn = isClosing
      ? smoothstep(Math.min(wCompact, hCompact), 0.35, 0.92)
      : smoothstep(Math.min(1, wCompact * 0.45 + hCompact * 0.55), 0.24, 0.92);

    const wFromCompact = clamp01((w - COMPACT.w) / (EXPANDED_SHORT.w - COMPACT.w));
    const hFromCompact = clamp01((h - COMPACT.h) / Math.max(1, expH - COMPACT.h));
    const morphProgress = isClosing
      ? Math.min(wFromCompact, hFromCompact)
      : Math.min(1, wFromCompact * 0.42 + hFromCompact * 0.58);

    if (compactRef.current) {
      if (!startedCompactRef.current || (isClosing && hasExpandedRef.current)) {
        compactRef.current.style.opacity = "0";
        applyOpticalBlur(compactRef.current, 0);
      } else if (mode === "compact" || (isClosing && !hasExpandedRef.current)) {
        const cScale = 0.88 + compactIn * 0.12;
        const cY = (1 - compactIn) * -5;
        const cBlur =
          compactIn >= 0.994 && speedNorm < 0.02
            ? 0
            : Math.pow(1 - compactIn, 1.3) * 5.6 + speedNorm * 1.1 * (1 - compactIn * 0.75);
        compactRef.current.style.opacity = String(compactIn);
        compactRef.current.style.transform = `translate3d(0, ${cY.toFixed(
          2
        )}px, 0) scale3d(${cScale.toFixed(4)}, ${cScale.toFixed(4)}, 1)`;
        applyOpticalBlur(compactRef.current, cBlur);
      } else {
        // Crossfade + liquid blur compact pill out as the island blooms into full card
        const compactOut = 1 - smoothstep(hFromCompact, 0.02, 0.44);
        const alpha = compactIn * compactOut;
        const cScale = 1 + hFromCompact * 0.09;
        const cY = hFromCompact * 10;
        const cBlur = (1 - compactOut) * 6.8 + speedNorm * 1.4;
        compactRef.current.style.opacity = String(alpha);
        compactRef.current.style.transform = `translate3d(0, ${cY.toFixed(
          2
        )}px, 0) scale3d(${cScale.toFixed(4)}, ${cScale.toFixed(4)}, 1)`;
        applyOpticalBlur(compactRef.current, cBlur);
      }
    }

    // Expanded card reveal choreography locked to expansion progress + Apple optical morph blur
    let avT = 0;
    let txT = 0;
    let acT = 0;

    if (mode !== "compact") {
      if (startedCompactRef.current) {
        avT = isClosing
          ? smoothstep(morphProgress, 0.5, 0.96)
          : smoothstep(morphProgress, 0.16, 0.86);
        txT = isClosing
          ? smoothstep(morphProgress, 0.56, 0.98)
          : smoothstep(morphProgress, 0.28, 0.94);
        acT = isClosing
          ? smoothstep(morphProgress, 0.64, 1.0)
          : smoothstep(morphProgress, 0.4, 0.98);
      } else {
        const widthRatio = clamp01((w - SEED.w) / (EXPANDED_SHORT.w - SEED.w));
        const heightRatio = clamp01((h - SEED.h) / Math.max(1, expH - SEED.h));
        const progress = isClosing
          ? Math.min(widthRatio, heightRatio)
          : Math.min(1, widthRatio * 0.42 + heightRatio * 0.58);

        avT = isClosing
          ? smoothstep(progress, 0.54, 0.96)
          : smoothstep(progress, 0.26, 0.88);
        txT = isClosing
          ? smoothstep(progress, 0.6, 0.98)
          : smoothstep(progress, 0.38, 0.94);
        acT = isClosing
          ? smoothstep(progress, 0.66, 1.0)
          : smoothstep(progress, 0.46, 0.98);
      }
    }

    if (avatarRef.current) {
      const avScale = 0.64 + avT * 0.36;
      const avX = (1 - avT) * 24;
      const avY = (1 - avT) * -10;
      const avBlur =
        avT >= 0.994 && speedNorm < 0.02
          ? 0
          : Math.pow(1 - avT, 1.35) * 5.8 + speedNorm * 1.2 * (1 - avT * 0.72);
      avatarRef.current.style.opacity = String(avT);
      avatarRef.current.style.transform = `translate3d(${avX.toFixed(
        2
      )}px, ${avY.toFixed(2)}px, 0) scale3d(${avScale.toFixed(
        4
      )}, ${avScale.toFixed(4)}, 1)`;
      applyOpticalBlur(avatarRef.current, avBlur);
    }

    if (textRef.current) {
      const txScale = 0.88 + txT * 0.12;
      const txY = (1 - txT) * -9;
      const txBlur =
        txT >= 0.994 && speedNorm < 0.02
          ? 0
          : Math.pow(1 - txT, 1.32) * 7.4 + speedNorm * 1.45 * (1 - txT * 0.7);
      textRef.current.style.opacity = String(txT);
      textRef.current.style.transform = `translate3d(0, ${txY.toFixed(
        2
      )}px, 0) scale3d(${txScale.toFixed(4)}, ${txScale.toFixed(4)}, 1)`;
      applyOpticalBlur(textRef.current, txBlur);
    }

    if (actionsRef.current) {
      const acScale = 0.86 + acT * 0.14;
      const acY = (1 - acT) * -7;
      const acBlur =
        acT >= 0.994 && speedNorm < 0.02
          ? 0
          : Math.pow(1 - acT, 1.35) * 6.2 + speedNorm * 1.15 * (1 - acT * 0.72);
      actionsRef.current.style.opacity = String(acT);
      actionsRef.current.style.transform = `translate3d(0, ${acY.toFixed(
        2
      )}px, 0) scale3d(${acScale.toFixed(4)}, ${acScale.toFixed(4)}, 1)`;
      applyOpticalBlur(actionsRef.current, acBlur);
    }
  };

  useEffect(() => {
    document.body.classList.add("dp-popup-body");
    applyFrameToDom(COLLAPSED.w, 0, COLLAPSED.r, 0, 0, "closing", 0);

    const triggerPopup = (next: PopupPayload) => {
      setActionFailed(false);
      const wasOpen = modeRef.current !== "closing" && activeIdRef.current !== null;
      const isSequentialNext = wasOpen && activeIdRef.current !== next.id;
      activeIdRef.current = next.id;

      if (isSequentialNext && modeRef.current === "expanded") {
        // Keep the island gracefully open while seamlessly morphing to the next queued message!
        springsRef.current.w.vel += 48;
        springsRef.current.h.vel += 38;
        setPayload(next);
        setSwapKey((k) => k + 1);
        return;
      }

      const initialMode: IslandMode = next.auto_expand ? "expanded" : "compact";
      startedCompactRef.current = !next.auto_expand;
      hasExpandedRef.current = next.auto_expand;
      modeRef.current = initialMode;
      setIslandMode(initialMode);
      setPayload(next);
      setAnimKey((k) => k + 1);
    };

    const unsubscribe = subscribeWithInitial<PopupPayload | null>([
      receive => api.onPopupTriggered(receive),
      receive => api.onPopupDismissed(() => receive(null)),
    ], api.getActivePopup, next => {
      if (next) triggerPopup(next);
      else {
        activeIdRef.current = null;
        modeRef.current = "closing";
        setIslandMode("closing");
      }
    });

    return () => {
      document.body.classList.remove("dp-popup-body");
      unsubscribe();
    };
  }, []);

  // Main spring loop driven directly in rAF (SEED -> COMPACT -> EXPANDED / height morph -> COLLAPSED)
  useEffect(() => {
    if (!payload) return;

    let rafId = 0;
    let warmRaf1 = 0;
    let warmRaf2 = 0;
    let cancelled = false;

    const isFreshPopup = animKey !== lastAnimKeyRef.current;
    if (isFreshPopup) {
      lastAnimKeyRef.current = animKey;
      springsRef.current = {
        w: { pos: SEED.w, vel: 140 },
        h: { pos: SEED.h, vel: 75 },
        r: { pos: SEED.r, vel: 0 },
        ear: { pos: SEED.ear, vel: 0 },
      };
      applyFrameToDom(SEED.w, SEED.h, SEED.r, SEED.ear, 0.9, modeRef.current, 0.4);
    }

    const startSpringClock = () => {
      if (cancelled) return;
      let lastTime = performance.now();

      const tick = (now: number) => {
        if (cancelled) return;
        const dt = Math.min(0.025, Math.max(0.004, (now - lastTime) / 1000));
        lastTime = now;

        const mode = modeRef.current;
        const isClosing = mode === "closing";
        const target =
          mode === "closing"
            ? COLLAPSED
            : mode === "compact"
            ? COMPACT
            : { w: EXPANDED_SHORT.w, h: expandedHRef.current, r: 30, ear: 14 };
        const sp = springsRef.current;

        const subDt = dt / 2;
        for (let i = 0; i < 2; i++) {
          if (isClosing) {
            stepSpring(sp.h, target.h, 460, 36, subDt);
            stepSpring(sp.w, target.w, 400, 34, subDt);
            stepSpring(sp.r, target.r, 380, 32, subDt);
            stepSpring(sp.ear, target.ear, 380, 32, subDt);
          } else if (mode === "compact") {
            stepSpring(sp.w, target.w, 370, 25.5, subDt);
            stepSpring(sp.h, target.h, 320, 24.5, subDt);
            stepSpring(sp.r, target.r, 320, 24.5, subDt);
            stepSpring(sp.ear, target.ear, 310, 24.0, subDt);
          } else {
            stepSpring(sp.w, target.w, 345, 23.6, subDt);
            stepSpring(sp.h, target.h, 285, 22.0, subDt);
            stepSpring(sp.r, target.r, 300, 23.0, subDt);
            stepSpring(sp.ear, target.ear, 290, 23.0, subDt);
          }
        }

        const w = Math.max(82, sp.w.pos);
        const h = Math.max(0, sp.h.pos);
        const r = Math.max(4, sp.r.pos);
        const ear = Math.max(0, sp.ear.pos);
        const shellOpacity = isClosing ? clamp01(h / 18) : clamp01(h / 10);
        const speedNorm = clamp01(
          (Math.abs(sp.w.vel) + Math.abs(sp.h.vel) * 1.45) / 760
        );

        applyFrameToDom(w, h, r, ear, shellOpacity, mode, speedNorm);

        const settled =
          Math.abs(sp.w.pos - target.w) < 0.2 &&
          Math.abs(sp.w.vel) < 0.35 &&
          Math.abs(sp.h.pos - target.h) < 0.2 &&
          Math.abs(sp.h.vel) < 0.35;

        if (!settled) {
          rafId = requestAnimationFrame(tick);
        } else {
          applyFrameToDom(
            target.w,
            target.h,
            target.r,
            target.ear,
            isClosing ? 0 : 1,
            mode,
            0
          );
        }
      };

      rafId = requestAnimationFrame(tick);
    };

    if (isFreshPopup) {
      warmRaf1 = requestAnimationFrame(() => {
        warmRaf2 = requestAnimationFrame(startSpringClock);
      });
    } else {
      startSpringClock();
    }

    return () => {
      cancelled = true;
      cancelAnimationFrame(warmRaf1);
      cancelAnimationFrame(warmRaf2);
      cancelAnimationFrame(rafId);
    };
  }, [payload, animKey, islandMode, expandedHeight]);

  const handleExpandFromCompact = () => {
    if (modeRef.current !== "compact") return;
    springsRef.current.w.vel += 110;
    springsRef.current.h.vel += 55;
    hasExpandedRef.current = true;
    modeRef.current = "expanded";
    setIslandMode("expanded");
  };

  const toggleSnoozeMenu = () => {
    if (snoozeMenu) {
      setSnoozeMenu(null);
      return;
    }
    const stage = stageRef.current;
    const split = snoozeSplitRef.current;
    if (!stage || !split) return;
    const sr = stage.getBoundingClientRect();
    const br = split.getBoundingClientRect();
    // 优先覆盖在按钮上向下展开（macOS 弹出菜单习惯）；舞台高度不足时整体上移，不越出窗口
    const top = Math.max(
      8,
      Math.min(br.top - sr.top, STAGE_H - SNOOZE_MENU_H - SNOOZE_MENU_EDGE)
    );
    setSnoozeMenu({ top, right: sr.right - br.right });
  };

  // 菜单打开时：点击外部 / Esc 关闭；弹窗切换或收起时自动关闭
  useEffect(() => {
    if (!snoozeMenu) return;
    const onDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (
        snoozeMenuRef.current?.contains(target) ||
        snoozeSplitRef.current?.contains(target)
      ) {
        return;
      }
      setSnoozeMenu(null);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setSnoozeMenu(null);
      }
    };
    document.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [snoozeMenu]);

  useEffect(() => {
    setSnoozeMenu(null);
  }, [payload?.id, islandMode]);

  /** minutes：稍后；"accept"：好友请求「同意」；省略：知道啦 / 好友通知稍后处理 */
  const handlePopupAction = async (minutes?: number | "accept") => {
    if (actionPendingRef.current || !payload) return;
    actionPendingRef.current = true;
    setActionPending(true);
    setActionFailed(false);
    setSnoozeMenu(null);
    const expected = payload;
    try {
      const next = minutes === "accept"
        ? await api.acceptContactRequest(expected.id)
        : minutes === undefined
        ? await api.acknowledgePopup(expected)
        : await api.snoozePopup(minutes, expected);
      // A newer queued message may already have arrived through the event stream.
      if (!next.active_popup && activeIdRef.current === expected.id) {
        activeIdRef.current = null;
        modeRef.current = "closing";
        setIslandMode("closing");
      }
      if (!next.active_popup && !isTauriRuntime() && !(import.meta.env.DEV && new URLSearchParams(window.location.search).has("device-lab")) && window.location.hash === "#popup") {
        window.setTimeout(() => {
          if (window.location.hash === "#popup" && activeIdRef.current === null) window.location.hash = "";
        }, 440);
      }
    } catch {
      // Keep the unread notification visible when the write/command failed.
      if (activeIdRef.current === expected.id) setActionFailed(true);
    } finally {
      actionPendingRef.current = false;
      setActionPending(false);
    }
  };

  const closing = islandMode === "closing";
  const queuedRemaining = payload?.queued_remaining ?? 0;
  const relativeTimeLabel = payload
    ? formatPopupRelativeTime(payload.created_at_ms, nowTick)
    : "";

  return (
    <div
      ref={stageRef}
      className="dp-island-stage"
      data-mode={islandMode}
      aria-hidden={closing || !payload}
      style={{ width: STAGE_W, height: STAGE_H }}
    >
      {/* Pre-blurred GPU-composited Apple multi-layer ambient shadow */}
      <div
        ref={ambientShadowRef}
        className="dp-island-ambient-shadow"
        aria-hidden="true"
      />
      <div
        ref={contactShadowRef}
        className="dp-island-contact-shadow"
        aria-hidden="true"
      />

      {/* Exact Apple G3 Continuous Curve Dynamic Island SVG shell */}
      <svg
        ref={svgShellRef}
        className="dp-island-svg-shell"
        width={STAGE_W}
        height={STAGE_H}
        viewBox={`0 0 ${STAGE_W} ${STAGE_H}`}
        aria-hidden="true"
      >
        <defs>
          <linearGradient id="dpIslandFill" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="#000000" />
            <stop offset="52%" stopColor="#06070A" />
            <stop offset="100%" stopColor="#0E1016" />
          </linearGradient>
          <linearGradient id="dpIslandRim" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="rgba(255,255,255,0)" />
            <stop offset="30%" stopColor="rgba(255,255,255,0.06)" />
            <stop offset="100%" stopColor="rgba(255,255,255,0.18)" />
          </linearGradient>
          <clipPath id="dpIslandLiveClip">
            <path ref={clipPathRef} d="" />
          </clipPath>
        </defs>

        <path ref={fillPathRef} d="" fill="url(#dpIslandFill)" />
        <path
          ref={rimPathRef}
          d=""
          fill="none"
          stroke="url(#dpIslandRim)"
          strokeWidth="1.2"
          clipPath="url(#dpIslandLiveClip)"
        />
      </svg>

      {/* Inner content clipped cleanly to the exact live SVG G3 clipPath */}
      <div
        className="dp-island-content-mask"
        style={{
          width: STAGE_W,
          height: STAGE_H,
          clipPath: "url(#dpIslandLiveClip)",
          pointerEvents: closing || !payload ? "none" : "auto",
        }}
      >
        {payload && (
          <>
            {/* Compact Dynamic Island pill */}
            <div
              ref={compactRef}
              className="dp-island-compact"
              role="button"
              tabIndex={islandMode === "compact" ? 0 : -1}
              aria-label={t.popupCompactAria(payload.sender_name)}
              onClick={handleExpandFromCompact}
              onKeyDown={(e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  handleExpandFromCompact();
                }
              }}
              style={{
                width: COMPACT.w,
                height: COMPACT.h,
                left: CENTER_X - COMPACT.w / 2,
                top: 0,
                pointerEvents: islandMode === "compact" ? "auto" : "none",
              }}
            >
              <div className="dp-island-compact-left">
                <div className="dp-island-compact-avatar">
                  <CharacterAvatar avatarId={payload.avatar_id} customAvatarUrl={payload.custom_avatar_url} size={30} seamless />
                </div>
                <span className="dp-island-compact-name">
                  {payload.sender_name}
                </span>
              </div>
              <div className="dp-island-compact-right">
                <span className="dp-island-compact-dot" aria-hidden="true" />
                <span>
                  {queuedRemaining > 0
                    ? t.popupCompactNewMsgs(queuedRemaining + 1)
                    : friendNotice
                    ? t.friends.popupCompact
                    : t.popupCompactNewMsg}
                </span>
              </div>
            </div>

            {/* Full expanded Dynamic Island card */}
            <div
              className="dp-island-inner"
              style={{
                width: EXPANDED_SHORT.w,
                height: expandedHeight,
                left: CENTER_X - EXPANDED_SHORT.w / 2,
                top: 0,
                pointerEvents: islandMode === "expanded" ? "auto" : "none",
              }}
            >
              {/* 图片人物持续待机；SVG 角色在消息展开时播放收到消息。 */}
              <div ref={avatarRef} className="dp-island-avatar">
                <div className="dp-island-figure">
                  <AvatarFigure avatarId={payload?.avatar_id} customAvatarUrl={payload?.custom_avatar_url} activity="received" active={islandMode === "expanded"} playbackKey={payload?.id} />
                </div>
              </div>

              <div className="dp-island-body">
                <div ref={textRef} className="dp-island-text-group">
                  <div
                    key={`tx-${swapKey}`}
                    className={swapKey > 0 ? "dp-island-swap-in" : undefined}
                  >
                    <div className="dp-island-header-row">
                      <span className="dp-island-header-sender">
                        {actionFailed ? t.actionFailed : friendNotice ? t.friends.popupHeader : localizePopupHeader(
                          payload.header_label,
                          payload.sender_name,
                          payload.is_snooze_followup,
                          payload.source_kind === "scheduled_reminder"
                        )}
                        {queuedRemaining > 0 && (
                          <span className="dp-island-queue-badge">
                            {t.popupQueueRemaining(queuedRemaining)}
                          </span>
                        )}
                      </span>
                      <span className="dp-island-header-time">
                        {relativeTimeLabel}
                      </span>
                    </div>

                    {/* 2.5-line soft gradient-mask scrollable message container */}
                    <div
                      ref={msgScrollRef}
                      className={`dp-island-message-scroll ${
                        isOverflowMsg ? "is-scrollable" : ""
                      } fade-${scrollFade}`}
                      onScroll={updateScrollMask}
                    >
                      <div ref={msgMeasureRef} className="dp-island-message">
                        {messageText}
                      </div>
                    </div>
                  </div>
                </div>

                <div ref={actionsRef} className="dp-island-actions">
                  {friendRequest && (
                    <button
                      type="button"
                      className="dp-island-btn snooze"
                      disabled={actionPending}
                      onClick={event => { if (event.detail <= 1) void handlePopupAction(); }}
                    >
                      <IconClock size={14} />
                      <span>{t.friends.popupLater}</span>
                    </button>
                  )}
                  {!friendNotice && (
                  <div ref={snoozeSplitRef} className="dp-island-split">
                    <button
                      type="button"
                      className="dp-island-btn snooze"
                      disabled={actionPending}
                      onClick={event => { if (event.detail <= 1) void handlePopupAction(10); }}
                    >
                      <IconClock size={14} />
                      <span>{t.popupSnooze}</span>
                    </button>
                    <span className="dp-island-split-divider" aria-hidden="true" />
                    <button
                      type="button"
                      className={`dp-island-btn snooze-more ${snoozeMenu ? "open" : ""}`}
                      aria-haspopup="menu"
                      aria-expanded={Boolean(snoozeMenu)}
                      aria-label={t.popupSnoozeMoreAria}
                      title={t.popupSnoozeMoreAria}
                      disabled={actionPending}
                      onClick={event => { if (event.detail <= 1) toggleSnoozeMenu(); }}
                    >
                      <IconChevronDown
                        size={14}
                        className={`dp-chevron ${snoozeMenu ? "rotated" : ""}`}
                      />
                    </button>
                  </div>
                  )}

                  <button
                    type="button"
                    className="dp-island-btn ack"
                    disabled={actionPending}
                    onClick={event => { if (event.detail <= 1) void handlePopupAction(friendRequest ? "accept" : undefined); }}
                  >
                    <IconCheck size={14} />
                    <span>{friendRequest ? t.friends.accept : t.popupAck}</span>
                  </button>
                </div>
              </div>
            </div>
          </>
        )}
      </div>

      {/* 稍后时长菜单：渲染在裁切层之外，避免被灵动岛轮廓截断 */}
      {snoozeMenuPresence.item && (
        <div
          ref={snoozeMenuRef}
          className={`dp-island-menu ${snoozeMenuPresence.closing ? "is-closing" : ""}`}
          role="menu"
          aria-label={t.popupSnoozeMoreAria}
          style={{
            top: snoozeMenuPresence.item.top,
            right: snoozeMenuPresence.item.right,
          }}
        >
          {SNOOZE_OPTIONS.map((minutes) => (
            <button
              key={minutes}
              type="button"
              role="menuitem"
              disabled={snoozeMenuPresence.closing || actionPending}
              onClick={event => { if (event.detail <= 1) void handlePopupAction(minutes); }}
            >
              {t.popupSnoozeOption(minutes)}
            </button>
          ))}
        </div>
      )}
    </div>
  );
};
