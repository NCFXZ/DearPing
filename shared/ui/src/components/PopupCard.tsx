import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, isTauriRuntime, type QuickSendState } from "../api";
import { I18nProvider, resolveLanguage, useI18n } from "../i18n";
import type { Contact, InstantPing, PopupInputRect, PopupLayout, PopupPointer, PopupPayload, ResolvedLanguage } from "../types";
import { isContactPaired } from "../utils/contactState";
import { isComposingKey } from "../utils/keyboard";
import { prefersReducedMotion, usePresence } from "../utils/motion";
import { canQuickSendTo, LAST_SEND_TARGET_STORAGE_KEY, pickLastSentRecipient, quickSendSelectableContacts } from "../utils/quickSend";
import { buildCameraCompactPath, buildPopupShellPath, cameraWingLayout, compactFallbackTop,
  normalizePopupLayout, readCameraWingMetrics, type CameraWingMetrics } from "../utils/popupLayout";
import { cameraContentTop, capsuleCompactSize, capsuleIslandGeometry, plainCompactSize, type CompactContentWidths } from "../utils/popupLayout";
import {
  macPopupFrames, macPopupFrameAt, macPopupContentOffset, macPopupContentHeight,
  macPopupOpacity, macPopupCompactOpacity, sameMacPopupPose, macPopupShadow,
  advanceMacPopupSpring, referenceSmoothProgress, createMacPopupSpringPose,
  advanceMacPopupSpringPose, snapMacPopupSpringPose, applyMacPopupSpringImpulse,
  poseFromMacPopupSpring, macPopupSpringSettled, macPopupPinchFrame, macPopupCompactWingShift,
  type MacPopupFrame, type MacPopupPose, type MacPopupSpringPose,
} from "../utils/macPopupMotion";
import { createPopupInputRegionSender, popupInputRegionFor } from "../utils/popupInputRegion";
import { popupMenuHoveredIndex } from "../utils/popupMenuHover";
import { buildReferenceNotchPath } from "../utils/notchShape";
import { buildG3RoundedRectPath } from "../utils/g3Squircle";
import { subscribeWithInitial } from "../utils/subscribeWithInitial";
import { useScrollFades } from "../utils/useScrollFades";
import { popupHoverState, popupPointerIsOver, popupClickAction, popupActionStillApplies, samePopupNotification, readPopupInteractionMetrics, readPopupSpringMetrics, transitionPopupInteraction,
  type PopupInteraction, type PopupInteractionEvent, type PopupInteractionMetrics } from "../utils/popupInteraction";
import { AvatarFigure } from "./AvatarFigure";
import { preparePopupAvatars } from "../avatar/popupPreload";
import { PopupWarmup } from "./PopupWarmup";
import appIconUrl from "../../../assets/icon/app-icon.svg";
import appIconSmallUrl from "../../../assets/icon/app-icon-small.svg";
import { CharacterAvatar } from "./Avatars";
import { IconArrowClockwise, IconCheck, IconChevronDown, IconClock, IconClose, IconDownload, IconMoon, IconReply, IconSend } from "./Icons";

const STAGE_W = 520;
const STAGE_H_DEFAULT = 308;
const CENTER_X = STAGE_W / 2;

const EXPANDED_SHORT = { w: 448, h: 124, r: 30, ear: 14 };
const EXPANDED_TWO_LINE = { w: 448, h: 142, r: 30, ear: 14 };
const EXPANDED_OVERFLOW = { w: 448, h: 158, r: 30, ear: 14 };
const REPLY_DRAWER_EXIT_MS = 180;
const REPLY_DRAWER_FALLBACK_H = 50;
const QUICK_SEND_FALLBACK_H = 104;
const QUICK_SEND_MENU_MAX_H = 156;
const QUICK_SEND_SENT_FLASH_MS = 340;
const IME_OUTSIDE_GRACE_MS = 80;
const COMPACT = { w: 276, h: 46, r: 22, ear: 10 };
const SEED = { w: 120, h: 20, r: 12, ear: 7 };
const COLLAPSED = { w: 102, h: 0, r: 6, ear: 2 };

/** 「稍后」时长菜单可选项（分钟）；主按钮固定为 10 分钟。后端限制 1–120 分钟。 */
const SNOOZE_OPTIONS = [5, 15, 30, 60, 120] as const;
/** 更新提醒「N 天后提醒我」可选天数；主按钮为 1 天。后端只接受这些值。 */
const UPDATE_REMIND_DAYS = [1, 3, 5, 7] as const;
type UpdateNoticeChoice = { accept: true } | { remindDays: number };
/** 菜单高度 = 选项数 × 28 + 上下内边距 4×2 + 描边 2 */
const popupMenuHeight = (count: number) => count * 28 + 10;
const SNOOZE_MENU_EDGE = 10;

// One command stream per webview document, including React remounts. Otherwise
// an old component's late clear could race a new component's geometry command.
const popupInputSender = createPopupInputRegionSender(region => api.setPopupInputRegion(region));
let popupFocusQueue = Promise.resolve();

function popupMenuItems(menu: HTMLDivElement | null): HTMLButtonElement[] {
  return Array.from(menu?.querySelectorAll<HTMLButtonElement>('button[role="menuitem"]:not(:disabled)') ?? []);
}

function focusPopupMenuItem(item: HTMLButtonElement | undefined) {
  item?.focus({ preventScroll: true });
  item?.scrollIntoView({ block: "nearest" });
}

function movePopupMenuFocus(event: React.KeyboardEvent<HTMLDivElement>) {
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
  const items = popupMenuItems(event.currentTarget);
  if (!items.length) return;
  const index = items.findIndex(item => item === document.activeElement);
  const last = items.length - 1;
  let next = 0;
  switch (event.key) {
    case "ArrowDown": next = (index + 1) % items.length; break;
    case "ArrowUp": next = index <= 0 ? last : index - 1; break;
    case "End": next = last; break;
  }
  event.preventDefault();
  focusPopupMenuItem(items[next]);
}

type IslandMode = "compact" | "expanded" | "closing";
type ScrollFadeState = "none" | "bottom" | "both" | "top";
type QuickSendCloseOptions = { notifyHost?: boolean; handoffToPayload?: PopupPayload };

function isMacPopup(layout: PopupLayout): boolean {
  return layout.shape === "plain" || layout.camera_width > 0 || document.documentElement.dataset.platform === "macos";
}

function popupIdentityKey(p: { id: string; occurrence_key?: string | null } | null): string | null {
  return p ? `${p.id}:${p.occurrence_key ?? ""}` : null;
}

function readStoredLastTarget(): string | null {
  try {
    return window.localStorage.getItem(LAST_SEND_TARGET_STORAGE_KEY);
  } catch {
    return null;
  }
}

function writeStoredLastTarget(targetId: string): void {
  try {
    window.localStorage.setItem(LAST_SEND_TARGET_STORAGE_KEY, targetId);
  } catch {
    /* ignore storage errors */
  }
}

interface MacInPlaceSwap {
  kind: "expanded" | "compact" | "bloom";
  next: PopupPayload;
  phase: "out" | "in";
  startedAt: number;
  fromAlpha: number;
  committed: boolean;
  inStartedAt: number;
}

const PopupHomeGroup: React.FC<{ mac: boolean; groupRef: React.RefObject<HTMLDivElement>; children: React.ReactNode }> =
  ({ mac, groupRef, children }) => mac ? <div ref={groupRef} className="dp-island-mac-home">{children}</div> : <>{children}</>;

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
  const windowsPopup = isTauriRuntime() && document.documentElement.dataset.platform === "windows";
  const [warming, setWarming] = useState(windowsPopup);
  const finishWarmup = useCallback(() => setWarming(false), []);
  const { t, localizeError, localizePopupHeader, localizePopupMessage, formatPopupRelativeTime } = useI18n();
  const [payload, setPayload] = useState<PopupPayload | null>(null);
  const [animKey, setAnimKey] = useState(0);
  const [swapKey, setSwapKey] = useState(0);
  const [islandMode, setIslandMode] = useState<IslandMode>("compact");
  const [nowTick, setNowTick] = useState(() => Date.now());
  const [stageHeight, setStageHeight] = useState<number>(() =>
    typeof window !== "undefined" && window.innerHeight >= 200
      ? Math.min(STAGE_H_DEFAULT, Math.round(window.innerHeight))
      : STAGE_H_DEFAULT
  );
  const [contacts, setContacts] = useState<Contact[]>([]);
  const [instantPings, setInstantPings] = useState<InstantPing[]>([]);
  const [selfDndEnabled, setSelfDndEnabled] = useState(false);
  const [contactsLoaded, setContactsLoaded] = useState(false);
  const autoExpandRef = useRef(true);
  const contactsRef = useRef<Contact[]>([]);
  contactsRef.current = contacts;
  const recipientTokensRef = useRef<Record<string, string>>({});
  const instantPingsRef = useRef<InstantPing[]>([]);
  instantPingsRef.current = instantPings;
  const [quickSendOpen, setQuickSendOpen] = useState(false);
  const quickSendOpenRef = useRef(false);
  const quickSendSessionRef = useRef<number | null>(null);
  const quickSendEventRevisionRef = useRef(-1);
  const [quickSendMounted, setQuickSendMounted] = useState(false);
  const quickSendMountedRef = useRef(false);
  quickSendMountedRef.current = quickSendMounted;
  const [quickSendTarget, setQuickSendTarget] = useState<{ id: string; token?: string }>({ id: "" });
  const { id: quickSendTargetId, token: quickSendTargetToken } = quickSendTarget;
  const setQuickSendTargetId = useCallback((id: string) => {
    setQuickSendTarget({ id, token: recipientTokensRef.current[id] });
  }, []);
  const [quickSendText, setQuickSendText] = useState("");
  const [quickSendSending, setQuickSendSending] = useState(false);
  const quickSendSendingRef = useRef(false);
  // WebView2 can deliver the notice created by a send before the command's response.
  // Hold it outside the shown-notice refs so the response hands off with the same
  // arrival motion as when the response comes first (macOS).
  // undefined means no event during the send; null means the host withdrew it.
  const sendArrivalRef = useRef<PopupPayload | null | undefined>(undefined);
  const [quickSendSent, setQuickSendSent] = useState(false);
  const [quickSendError, setQuickSendError] = useState<string | null>(null);
  const [quickSendMenu, setQuickSendMenu] = useState<{
    top: number;
    left: number;
    flipUp: boolean;
  } | null>(null);
  const quickSendMenuPresence = usePresence(quickSendMenu);
  const quickSendMenuOpenRef = useRef(false);
  quickSendMenuOpenRef.current = Boolean(quickSendMenu);
  const quickSendMenuEntry = useRef<"first" | "last" | "selected">("selected");
  const quickSendMeasuredRef = useRef(false);
  const [quickSendMeasuredEpoch, setQuickSendMeasuredEpoch] = useState(0);
  const quickSendRef = useRef<HTMLDivElement>(null);
  const quickSendInputRef = useRef<HTMLInputElement>(null);
  const quickSendTargetBtnRef = useRef<HTMLButtonElement>(null);
  const quickSendMenuRef = useRef<HTMLDivElement>(null);
  const quickSendCloseTimerRef = useRef<number | undefined>(undefined);
  const openQuickSendRef = useRef<(revision: number) => void>(() => {});
  const closeQuickSendRef = useRef<(opts?: QuickSendCloseOptions) => void>(() => {});
  const [replyOpen, setReplyOpen] = useState(false);
  const [replyText, setReplyText] = useState("");
  const [replySending, setReplySending] = useState(false);
  const replyOpenRef = useRef(false);
  replyOpenRef.current = replyOpen;
  const replyDrawerRef = useRef<HTMLDivElement>(null);
  const replyInputRef = useRef<HTMLInputElement>(null);
  const composingInput = useRef<{ element: HTMLInputElement; endedAt?: number } | null>(null);
  const onCompositionStart = (event: React.CompositionEvent<HTMLInputElement>) => {
    composingInput.current = { element: event.currentTarget };
  };
  const finishComposition = (element: HTMLInputElement) => {
    if (composingInput.current?.element === element) {
      composingInput.current.endedAt = performance.now();
    }
  };
  const activeComposition = () => {
    const composition = composingInput.current;
    if (!composition) return null;
    return (quickSendOpenRef.current && composition.element === quickSendInputRef.current) ||
      (replyOpenRef.current && composition.element === replyInputRef.current) ? composition : null;
  };
  const ignoreComposingOutsideClick = () => {
    const composition = activeComposition();
    return Boolean(composition && (composition.endedAt === undefined ||
      performance.now() - composition.endedAt < IME_OUTSIDE_GRACE_MS));
  };
  const isComposerImeKey = (event: KeyboardEvent) => {
    const composition = activeComposition();
    return isComposingKey(event) || (composition !== null && composition.endedAt === undefined);
  };
  const [actionPending, setActionPending] = useState(false);
  const [actionFailed, setActionFailed] = useState(false);
  const [layout, setLayout] = useState<PopupLayout>(() => normalizePopupLayout(null));
  const [layoutReady, setLayoutReady] = useState(false);
  const [compactMeasuredId, setCompactMeasuredId] = useState<string | null>(null);
  const [expandedMeasuredId, setExpandedMeasuredId] = useState<string | null>(null);
  const [liveQueuedRemaining, setLiveQueuedRemaining] = useState<number | null>(null);
  const [macSwapEpoch, setMacSwapEpoch] = useState(0);
  const [macSwappingOut, setMacSwappingOut] = useState(false);
  const mac = isMacPopup(layout);
  const [macExpandedMounted, setMacExpandedMounted] = useState(false);
  const macContentRef = useRef<HTMLDivElement>(null);
  const macHomeRef = useRef<HTMLDivElement>(null);
  const headerLayerRef = useRef<HTMLDivElement>(null);
  const quickRowLayerRef = useRef<HTMLDivElement>(null);
  // Use the same unscaled, integer height as offsetHeight in the live frame.
  // Update it with the other first-paint measurements and on actual resizes.
  const measuredHome = useRef<{ node: HTMLDivElement; height: number } | null>(null);
  const measureHome = useCallback(() => {
    const node = macHomeRef.current;
    if (windowsPopup && node) measuredHome.current = { node, height: node.offsetHeight };
  }, [windowsPopup]);
  const leftWingRef = useRef<HTMLButtonElement>(null);
  const rightWingRef = useRef<HTMLButtonElement>(null);
  const macContentMetricsRef = useRef({
    duration: 0, exitDuration: 0, compactEnterDuration: 0, swapOutDuration: 0, swapInDuration: 0,
    scale: 1, swapScale: 1, homeBlur: 0, headerBlur: 0, swapBlur: 0, wingShift: 0, previewRatio: 0,
  });
  const macMotionRef = useRef({
    initialized: false, pos: 0, vel: 0, content: 0, contentFrom: 0, contentTarget: 0,
    contentStarted: 0, contentDuration: 0, compactReveal: 1, compactRevealFrom: 1,
    compactRevealTarget: 1, compactRevealStarted: 0, compactRevealDuration: 0,
    opening: false, peek: { pos: 0, vel: 0 }, presence: { pos: 0, vel: 0 }, closing: false,
    pose: null as MacPopupPose | null, springPose: null as MacPopupSpringPose | null,
    goal: null as MacPopupPose | null, flightProgress: { pos: 0, vel: 0 } as SpringVar,
    lastTime: 0, useSwapSpring: false, swap: null as MacInPlaceSwap | null,
  });
  const queuedRemaining = liveQueuedRemaining ?? payload?.queued_remaining ?? 0;
  // 更新提醒：「N 天后提醒我」与「下载 / 安装」，无回复；头像位换成软件图标
  const updateAvailable = payload?.source_kind === "update_available";
  const updateNotice = updateAvailable || payload?.source_kind === "update_ready";
  const [wingMetrics, setWingMetrics] = useState<CameraWingMetrics | null>(null);
  const [compactContent, setCompactContent] = useState<CompactContentWidths | null>(null);
  const cameraWings = useMemo(() => wingMetrics && compactContent
    ? cameraWingLayout(layout, STAGE_W, wingMetrics, compactContent) : null, [layout, wingMetrics, compactContent]);
  const compactSize = useMemo(() => layout.shape === "capsule" && wingMetrics && compactContent ? capsuleCompactSize(wingMetrics, compactContent)
    : (layout.shape === "plain" || (mac && layout.camera_width === 0)) && wingMetrics && compactContent
    ? plainCompactSize(wingMetrics, compactContent) : COMPACT, [mac, layout.shape, layout.camera_width, wingMetrics, compactContent]);
  // A live locale can change compact widths without changing payload identity
  // or full height. Retarget Mac geometry from its current pose in that case.
  const macGeometry = useMemo(() => mac ? { layout, cameraWings, compactSize } : null,
    [mac, layout, cameraWings, compactSize]);
  const compactSizeRef = useRef(compactSize);
  const wingMetricsRef = useRef(wingMetrics);
  const senderLabelRef = useRef<HTMLSpanElement>(null);
  const noticeLabelRef = useRef<HTMLSpanElement>(null);
  const cameraWingsRef = useRef(cameraWings);
  const [reduceMotion, setReduceMotion] = useState(prefersReducedMotion);
  const [interaction, setInteraction] = useState<PopupInteraction>({ expanded: false, source: null, hovered: false });
  const interactionRef = useRef(interaction);
  const nativePointerRef = useRef<PopupPointer | null>(null);
  const nativeHoverAuthorityRef = useRef(false);
  const interactionMetricsRef = useRef<PopupInteractionMetrics>({ openDelay: 0, closeDelay: 0, growWidth: 0, growHeight: 0 });
  const macInteractionMetricsRef = useRef<PopupInteractionMetrics>({ openDelay: 0, closeDelay: 0, growWidth: 0, growHeight: 0 });
  const springMetricsRef = useRef<ReturnType<typeof readPopupSpringMetrics>>({ interaction: null, open: null, close: null, swap: null });
  const collapsingRef = useRef(false);
  const layoutRef = useRef(layout);
  const floatingTopRef = useRef(0);
  const actionPendingRef = useRef(false);
  const [expandedHeight, setExpandedHeight] = useState<number>(EXPANDED_SHORT.h);
  const [isOverflowMsg, setIsOverflowMsg] = useState(false);
  const [scrollFade, setScrollFade] = useState<ScrollFadeState>("none");
  const [snoozeMenu, setSnoozeMenu] = useState<{
    top: number;
    right: number;
    flipUp: boolean;
    initialFocus?: "first" | "last";
  } | null>(null);
  const snoozeMenuPresence = usePresence(snoozeMenu);
  const menuBlockedRef = useRef(false);
  menuBlockedRef.current = Boolean(snoozeMenuPresence.item || quickSendMenuPresence.item);
  const snoozeSplitRef = useRef<HTMLDivElement>(null);
  const snoozeMoreRef = useRef<HTMLButtonElement>(null);
  const snoozeMenuRef = useRef<HTMLDivElement>(null);
  const inputFrameRef = useRef<MacPopupFrame | null>(null);
  const inputRoundedRef = useRef(false);
  const inputMenuRef = useRef<PopupInputRect | null>(null);
  const menuRowsRef = useRef<{ element: HTMLButtonElement; rect: PopupInputRect }[]>([]);

  // Direct DOM refs so 60/120fps spring physics & optical morph blur run with ZERO React re-renders per frame
  const stageRef = useRef<HTMLDivElement>(null);
  useScrollFades(stageRef, mac);
  const svgShellRef = useRef<SVGSVGElement>(null);
  const fillPathRef = useRef<SVGPathElement>(null);
  const rimPathRef = useRef<SVGPathElement>(null);
  const clipPathRef = useRef<SVGPathElement>(null);
  const mainShellRef = useRef<SVGGElement>(null);
  const cameraShellRef = useRef<SVGGElement>(null);
  const cameraPathRef = useRef<SVGPathElement>(null);
  const ambientShadowRef = useRef<HTMLDivElement>(null);
  const contactShadowRef = useRef<HTMLDivElement>(null);
  const compactRef = useRef<HTMLDivElement>(null);
  const avatarRef = useRef<HTMLDivElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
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
  const activePayloadRef = useRef<PopupPayload | null>(null);
  const pendingReplacementRef = useRef<PopupPayload | null>(null);
  const showReplacementRef = useRef<(next: PopupPayload) => void>(() => {});
  const queuedStateRef = useRef<PopupPayload | null>(null);
  const queueRequestRef = useRef(false);
  const quitTokenRef = useRef<number | null>(null);
  const [quitToken, setQuitToken] = useState<number | null>(null);
  const completionReceiptRef = useRef<string | null>(null);
  const springsRef = useRef({
    w: { pos: SEED.w, vel: 0 } as SpringVar,
    h: { pos: SEED.h, vel: 0 } as SpringVar,
    r: { pos: SEED.r, vel: 0 } as SpringVar,
    ear: { pos: SEED.ear, vel: 0 } as SpringVar,
    peek: { pos: 0, vel: 0 } as SpringVar,
  });

  const refreshMenuHover = () => {
    const authority = nativeHoverAuthorityRef.current && isMacPopup(layoutRef.current);
    const activeMenuEl = quickSendMenuRef.current ?? snoozeMenuRef.current;
    if (authority && activeMenuEl) activeMenuEl.dataset.nativeHoverAuthority = "true";
    const rows = menuRowsRef.current;
    const hovered = popupMenuHoveredIndex(nativePointerRef.current, rows.map(row => row.rect),
      authority && inputMenuRef.current !== null && modeRef.current === "expanded" && !document.hidden
        && !actionPendingRef.current && !quickSendSendingRef.current && quitTokenRef.current === null);
    rows.forEach((row, index) => {
      const value = index === hovered && !row.element.disabled ? "true" : "false";
      if (row.element.dataset.nativeHovered !== value) row.element.dataset.nativeHovered = value;
    });
  };
  const clearMenuHover = () => {
    for (const row of menuRowsRef.current) row.element.dataset.nativeHovered = "false";
    menuRowsRef.current = [];
  };
  const hideCompactDuringDeparture = () => {
    if (isMacPopup(layoutRef.current) && compactRef.current) compactRef.current.style.opacity = "0";
  };
  const clearPopupInput = () => {
    clearMenuHover();
    inputFrameRef.current = null;
    inputMenuRef.current = null;
    if (isMacPopup(layoutRef.current)) popupInputSender.clear();
  };
  const publishPopupInput = () => {
    if (!isMacPopup(layoutRef.current)) return;
    const enabled = macMotionRef.current.initialized
      && (activeIdRef.current !== null || quickSendOpenRef.current)
      && modeRef.current !== "closing" && !document.hidden && quitTokenRef.current === null;
    popupInputSender.publish(popupInputRegionFor(inputFrameRef.current, inputRoundedRef.current, inputMenuRef.current, enabled));
  };

  useLayoutEffect(() => {
    if (!mac) return;
    clearPopupInput();
    const onVisibility = () => {
      if (document.hidden) popupInputSender.clear();
      else publishPopupInput();
      refreshMenuHover();
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => { document.removeEventListener("visibilitychange", onVisibility); popupInputSender.clear(); };
  }, [mac]);

  useLayoutEffect(() => {
    clearMenuHover();
    inputMenuRef.current = null;
    if (mac && quickSendMenu && !quickSendMenuPresence.closing && modeRef.current === "expanded" && quickSendOpenRef.current) {
      const menu = quickSendMenuRef.current;
      if (menu) {
        const width = menu.offsetWidth, height = menu.offsetHeight;
        inputMenuRef.current = { left: quickSendMenu.left, top: quickSendMenu.top, width, height };
        const origin = inputMenuRef.current;
        menuRowsRef.current = [...menu.querySelectorAll<HTMLButtonElement>('button[role="menuitem"]')].map(element => ({ element,
          rect: { left: origin.left + element.offsetLeft, top: origin.top + element.offsetTop - menu.scrollTop,
            width: element.offsetWidth, height: element.offsetHeight } }));
      }
    } else if (mac && snoozeMenu && !snoozeMenuPresence.closing && modeRef.current === "expanded") {
      const menu = snoozeMenuRef.current;
      if (menu) {
        // CSS entry scaling must not shrink the cached final clickable menu.
        const width = menu.offsetWidth, height = menu.offsetHeight;
        inputMenuRef.current = { left: STAGE_W - snoozeMenu.right - width, top: snoozeMenu.top, width, height };
        const origin = inputMenuRef.current;
        menuRowsRef.current = [...menu.querySelectorAll<HTMLButtonElement>('button[role="menuitem"]')].map(element => ({ element,
          rect: { left: origin.left + element.offsetLeft, top: origin.top + element.offsetTop,
            width: element.offsetWidth, height: element.offsetHeight } }));
      }
    }
    refreshMenuHover();
    publishPopupInput();
  }, [mac, snoozeMenu, snoozeMenuPresence.item, snoozeMenuPresence.closing, quickSendMenu, quickSendMenuPresence.item, quickSendMenuPresence.closing, quickSendOpen, islandMode, t, contacts]);

  useLayoutEffect(() => { refreshMenuHover(); }, [actionPending, quickSendSending]);

  const applyInteraction = (event: PopupInteractionEvent) => {
    if (event.type !== "show" && ((!activeIdRef.current && !quickSendOpenRef.current) || modeRef.current === "closing")) return;
    const previous = interactionRef.current;
    const reference = isMacPopup(layoutRef.current);
    const next = transitionPopupInteraction(previous, event, actionPendingRef.current || menuBlockedRef.current, reference);
    if (next === previous) return;
    interactionRef.current = next;
    setInteraction(next);
    if (event.type === "show") return;
    if (next.expanded && !previous.expanded) {
      collapsingRef.current = false;
      if (reference) {
        macMotionRef.current.swap = null;
        macMotionRef.current.useSwapSpring = false;
        setMacSwappingOut(false);
        hideCompactDuringDeparture();
        setMacExpandedMounted(true);
      }
      else { springsRef.current.w.vel += 110; springsRef.current.h.vel += 55; }
      hasExpandedRef.current = true;
      modeRef.current = "expanded";
      setIslandMode("expanded");
    } else if (!next.expanded && previous.expanded) {
      // This changes presentation only: the active notification and its unread state stay intact.
      if (reference) {
        macMotionRef.current.swap = null;
        macMotionRef.current.useSwapSpring = false;
        setMacSwappingOut(false);
      }
      collapsingRef.current = true;
      startedCompactRef.current = true;
      hasExpandedRef.current = false;
      modeRef.current = "compact";
      setIslandMode("compact");
    }
  };

  const pointInsidePopup = (pointer: PopupPointer) => popupPointerIsOver(pointer, (x, y) => {
    if (fillPathRef.current?.isPointInFill(new DOMPoint(x, y))) return true;
    const menu = inputMenuRef.current;
    return Boolean(menu && x >= menu.left && x <= menu.left + menu.width && y >= menu.top && y <= menu.top + menu.height);
  });
  const handlePopupClick = (pointer: PopupPointer) => {
    if (!isMacPopup(layoutRef.current) || !Number.isFinite(pointer.x) || !Number.isFinite(pointer.y)) return;
    const inside = pointInsidePopup(pointer);
    if (!inside && ignoreComposingOutsideClick()) return;
    if (quickSendOpenRef.current) {
      if (!inside) {
        if (quickSendMenuOpenRef.current) setQuickSendMenu(null);
        else closeQuickSendRef.current();
      }
      return;
    }
    const event = popupClickAction(modeRef.current, inside);
    if (event?.type === "collapse" && menuBlockedRef.current) setSnoozeMenu(null);
    else if (event) {
      if (event.type === "collapse" && replyOpenRef.current) {
        setReplyOpen(false);
      }
      applyInteraction(event);
    }
  };
  const reconcileNativePointer = () => {
    const pointer = nativePointerRef.current;
    if (!pointer || !isMacPopup(layoutRef.current)) return;
    const hovered = pointInsidePopup(pointer);
    refreshMenuHover();
    if (stageRef.current) {
      Object.assign(stageRef.current.dataset, { hoverInput: "native", pointerX: String(pointer.x),
        pointerY: String(pointer.y), pointerInsideWindow: String(pointer.inside_window) });
    }
    applyInteraction({ type: hovered ? "enter" : "leave" });
  };

  const applyMacFrame = () => {
    const design = wingMetricsRef.current;
    if (!design) return;
    const motion = macMotionRef.current;
    const frames = macPopupFrames(layoutRef.current, compactSizeRef.current, cameraWingsRef.current, design,
      STAGE_W, EXPANDED_SHORT.w, expandedHRef.current, floatingTopRef.current, EXPANDED_SHORT.r);
    const frame = motion.pose?.frame ?? frames.origin;
    const path = frames.rounded
      ? buildG3RoundedRectPath(frame.width, frame.height, frame.bottomRadius, frame.left, frame.top)
      : buildReferenceNotchPath(frame.left + frame.width / 2, frame.width, frame.height,
        frame.topRadius, frame.bottomRadius, frame.top);
    inputFrameRef.current = path ? frame : null;
    inputRoundedRef.current = frames.rounded;
    publishPopupInput();
    const opacity = macPopupOpacity(motion.initialized, motion.presence.pos);
    if (fillPathRef.current) { fillPathRef.current.setAttribute("d", path); fillPathRef.current.setAttribute("fill", "var(--island-camera-fill)"); }
    if (rimPathRef.current) rimPathRef.current.style.opacity = "0";
    if (clipPathRef.current) clipPathRef.current.setAttribute("d", path);
    if (mainShellRef.current) mainShellRef.current.style.opacity = "1";
    if (cameraShellRef.current) cameraShellRef.current.style.opacity = "0";
    if (cameraPathRef.current) cameraPathRef.current.setAttribute("d", "");
    if (svgShellRef.current) {
      svgShellRef.current.style.opacity = String(opacity.shell);
      svgShellRef.current.style.setProperty("--island-shadow-progress", String(motion.pose ? macPopupShadow(motion.pose) : 0));
      svgShellRef.current.style.filter = "var(--island-hover-shadow)";
    }
    if (ambientShadowRef.current) ambientShadowRef.current.style.opacity = "0";
    if (contactShadowRef.current) contactShadowRef.current.style.opacity = "0";
    const metrics = macContentMetricsRef.current;
    if (compactRef.current) {
      const compactOut = Boolean(motion.swap && motion.swap.kind === "compact" && motion.swap.phase === "out");
      const current = !quickSendMountedRef.current && (samePopupNotification(activePayloadRef.current, payload) || compactOut) && lastAnimKeyRef.current === animKey;
      const compactAlpha = current
        ? macPopupCompactOpacity(modeRef.current, motion.content, opacity.content, motion.compactReveal) : 0;
      compactRef.current.style.opacity = String(compactAlpha);
      compactRef.current.style.filter = "none";
      const slide = clamp01(motion.presence.pos) * clamp01(motion.compactReveal);
      if (cameraWingsRef.current) {
        compactRef.current.style.transform = "none";
        const shift = compactAlpha > 0 && !reduceMotion ? macPopupCompactWingShift(slide, metrics.wingShift) : 0;
        if (leftWingRef.current) leftWingRef.current.style.transform = shift > 0.05 ? `translate3d(${shift.toFixed(2)}px, 0, 0)` : "none";
        if (rightWingRef.current) rightWingRef.current.style.transform = shift > 0.05 ? `translate3d(${(-shift).toFixed(2)}px, 0, 0)` : "none";
      } else {
        if (leftWingRef.current) leftWingRef.current.style.transform = "none";
        if (rightWingRef.current) rightWingRef.current.style.transform = "none";
        if (compactAlpha > 0 && !reduceMotion && slide < 0.998) {
          const s = metrics.swapScale + (1 - metrics.swapScale) * slide;
          const ty = (1 - slide) * -3;
          compactRef.current.style.transform = `translate3d(0, ${ty.toFixed(2)}px, 0) scale(${s.toFixed(4)})`;
        } else {
          compactRef.current.style.transform = "none";
        }
      }
    }
    if (!windowsPopup) {
      for (const element of [avatarRef.current, textRef.current, actionsRef.current]) {
        if (element) { element.style.opacity = "1"; element.style.transform = "none"; element.style.removeProperty("filter"); }
      }
    }
    const content = clamp01(motion.content);
    const inSwap = Boolean(motion.swap && (motion.swap.kind === "expanded" || motion.swap.kind === "bloom"));
    const baseScale = inSwap ? metrics.swapScale : metrics.scale;
    const baseHomeBlur = inSwap ? metrics.swapBlur : metrics.homeBlur;
    const baseHeaderBlur = inSwap ? metrics.swapBlur * 0.65 : metrics.headerBlur;
    if (macContentRef.current) {
      macContentRef.current.style.opacity = String(content * opacity.content);
      macContentRef.current.style.transformOrigin = "center top";
      macContentRef.current.style.transform = content < 0.999 ? `scale(${baseScale + (1 - baseScale) * content})` : "none";
    }
    if (macHomeRef.current) {
      const home = macHomeRef.current;
      home.style.opacity = String(content);
      // Camera-safe content, in-place swaps, and every removal have no vertical move.
      // Avoid flushing layout after the frame's style writes just to multiply by zero.
      const cached = measuredHome.current;
      const offset = !inSwap && layoutRef.current.camera_width <= 0 && motion.opening && content < 1
        ? macPopupContentOffset(layoutRef.current, cached?.node === home ? cached.height : home.offsetHeight, true, content) : 0;
      home.style.transform = offset ? `translateY(${offset}px)` : "none";
      const blur = `${(baseHomeBlur * (1 - content)).toFixed(2)}px`;
      const headerBlur = `${(baseHeaderBlur * (1 - content)).toFixed(2)}px`;
      if (windowsPopup) {
        // Keep the same filters on their existing layers. Updating inherited
        // properties on the group invalidates every child, including SVG paths.
        const filter = `blur(${blur})`;
        for (const layer of [avatarRef.current, msgScrollRef.current, actionsRef.current, quickRowLayerRef.current]) {
          if (layer) layer.style.filter = filter;
        }
        if (headerLayerRef.current) headerLayerRef.current.style.filter = `blur(${headerBlur})`;
      } else {
        home.style.setProperty("--mac-home-blur", blur);
        home.style.setProperty("--mac-header-blur", headerBlur);
      }
    }
    if (stageRef.current) {
      stageRef.current.dataset.motionProgress = String(motion.pos);
      stageRef.current.dataset.previewProgress = String(motion.peek.pos);
      stageRef.current.dataset.presenceProgress = String(motion.presence.pos);
      stageRef.current.dataset.frameProgress = String(motion.flightProgress.pos);
      stageRef.current.dataset.shadowProgress = String(motion.pose ? macPopupShadow(motion.pose) : 0);
    }
    reconcileNativePointer();
  };

  const tryPresentPending = () => {
    const state = queuedStateRef.current;
    // Only compact presentations proactively rotate to a fresh incoming arrival.
    // An expanded notification keeps the user's current reading intact and signals +N.
    if (quitTokenRef.current !== null || !isMacPopup(layoutRef.current) || modeRef.current !== "compact"
      || actionPendingRef.current || menuBlockedRef.current || pendingReplacementRef.current || queueRequestRef.current) return;
    const swap = macMotionRef.current.swap;
    const candidate = swap && swap.kind === "compact" && swap.phase === "out" ? swap.next : activePayloadRef.current;
    if (!candidate || candidate.is_preview) return;
    if (!samePopupNotification(candidate, state) || !(state?.queued_remaining && state.queued_remaining > 0)) return;
    queueRequestRef.current = true;
    let changed = false;
    void api.presentNextPendingPopup({ id: candidate.id, occurrence_key: candidate.occurrence_key ?? null })
      .then(result => {
        changed = result;
        if (!result && queuedStateRef.current && samePopupNotification(activePayloadRef.current, queuedStateRef.current)) {
          setLiveQueuedRemaining(queuedStateRef.current.queued_remaining ?? 0);
        }
      }).catch(() => {})
      .finally(() => { queueRequestRef.current = false; if (changed) tryPresentPending(); });
  };
  const completeMacDeparture = () => {
    clearPopupInput();
    if (!quickSendOpenRef.current && quickSendMountedRef.current) {
      quickSendMountedRef.current = false;
      setQuickSendMounted(false);
    }
    const token = quitTokenRef.current;
    const receipt = `${lastAnimKeyRef.current}:${token ?? "notification"}`;
    if (completionReceiptRef.current !== receipt) {
      completionReceiptRef.current = receipt;
      void api.notifyPopupAnimationFinished(token).catch(() => {});
    }
    if (token !== null) return;
    const next = pendingReplacementRef.current;
    if (!next) return;
    pendingReplacementRef.current = null;
    showReplacementRef.current(next);
  };

  useEffect(() => subscribeWithInitial<number | null>([
    receive => api.onPrepareQuit(receive),
  ], async () => null, token => {
    if (token === null || !Number.isSafeInteger(token) || token < 0 || !isMacPopup(layoutRef.current)) return;
    quitTokenRef.current = token;
    setQuitToken(token);
    pendingReplacementRef.current = null;
    macMotionRef.current.swap = null;
    macMotionRef.current.useSwapSpring = false;
    setMacSwappingOut(false);
    clearPopupInput();
    activeIdRef.current = null;
    activePayloadRef.current = null;
    sendArrivalRef.current = undefined;
    setSnoozeMenu(null);
    setQuickSendMenu(null);
    quickSendSessionRef.current = null;
    quickSendOpenRef.current = false;
    setQuickSendOpen(false);
    setReplyOpen(false);
    setReplyText("");
    modeRef.current = "closing";
    hideCompactDuringDeparture();
    setIslandMode("closing");
    const motion = macMotionRef.current;
    if (!motion.initialized || !motion.pose || motion.pose.presence <= 0) completeMacDeparture();
  }), []);

  useEffect(() => subscribeWithInitial([api.onStateChanged], api.getAppState, state => {
    recipientTokensRef.current = state.recipient_tokens ?? {};
    autoExpandRef.current = state.preferences?.auto_expand_popup ?? true;
    setContacts(state.contacts ?? []);
    setInstantPings(state.instant_pings ?? []);
    setSelfDndEnabled(Boolean(state.preferences?.dnd_enabled));
    setContactsLoaded(true);
    const prev = queuedStateRef.current;
    const nextActive = state.active_popup ?? null;
    queuedStateRef.current = nextActive;
    const motion = macMotionRef.current;
    if (motion.swap && nextActive && samePopupNotification(motion.swap.next, nextActive)) {
      motion.swap.next = nextActive;
    }
    const heldArrival = sendArrivalRef.current;
    if (nextActive && heldArrival && samePopupNotification(heldArrival, nextActive)) {
      sendArrivalRef.current = nextActive;
    }
    if (nextActive && samePopupNotification(activePayloadRef.current, nextActive)) {
      const prevCount = prev && samePopupNotification(prev, nextActive)
        ? (prev.queued_remaining ?? 0) : (activePayloadRef.current?.queued_remaining ?? 0);
      const nextCount = nextActive.queued_remaining ?? 0;
      if (activePayloadRef.current?.reply_to_message !== nextActive.reply_to_message
        || activePayloadRef.current?.origin_contact_id !== nextActive.origin_contact_id) {
        setPayload(shown => shown && samePopupNotification(shown, nextActive)
          ? {
              ...shown,
              header_label: nextActive.header_label,
              reply_to_message: nextActive.reply_to_message,
              origin_contact_id: nextActive.origin_contact_id,
            }
          : shown);
      }
      activePayloadRef.current = nextActive;
      // In compact mode, defer raising the badge text when a fresh arrival is about to
      // pinch-swap to B so A's right wing doesn't widen 2ms before fading out.
      if (modeRef.current !== "compact" || nextCount <= prevCount || nextActive.is_preview) {
        setLiveQueuedRemaining(nextCount);
      }
      if (isMacPopup(layoutRef.current) && modeRef.current === "expanded" && !motion.swap
        && nextCount > prevCount && !prefersReducedMotion() && motion.springPose) {
        // Gentle symmetric Apple Dynamic Island knock impulse: top stays anchored & camera-safe.
        applyMacPopupSpringImpulse(motion.springPose, { width: 92, left: -46, height: 68 });
        motion.useSwapSpring = true;
        motion.lastTime = performance.now();
        setMacSwapEpoch(e => e + 1);
      }
    }
    tryPresentPending();
  }, undefined, 500), []);

  useEffect(() => {
    if (!windowsPopup || !contactsLoaded) return;
    const busy = () => Boolean(activeIdRef.current || queuedStateRef.current || quickSendMountedRef.current || quitTokenRef.current);
    if (!busy()) return preparePopupAvatars(contacts, autoExpandRef.current, reduceMotion, busy);
  }, [windowsPopup, contacts, contactsLoaded, islandMode, quickSendMounted, reduceMotion]);

  useEffect(() => {
    if (modeRef.current === "compact") tryPresentPending();
  }, [payload?.id, payload?.occurrence_key, actionPending, snoozeMenuPresence.item]);

  useEffect(() => {
    const onResize = () => {
      if (window.innerHeight >= 200) {
        setStageHeight(Math.min(STAGE_H_DEFAULT, Math.round(window.innerHeight)));
      }
    };
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  // 好友请求 / 已同意：本地化文案，动作分别为「稍后 + 同意」与「知道啦」，无稍后时长
  const friendRequest = payload?.source_kind === "contact_request";
  const friendNotice = friendRequest || payload?.source_kind === "contact_accepted";
  const messageText = payload ? localizePopupMessage(payload) : "";
  const canReply = useMemo(() => {
    if (!payload || friendNotice || updateNotice) return false;
    if (payload.is_preview) return true;
    if (!payload.origin_contact_id) return false;
    if (!contactsLoaded) return true;
    const target = contacts.find((c) => c.id === payload.origin_contact_id);
    return Boolean(target && (target.is_self || isContactPaired(target)));
  }, [payload, friendNotice, updateNotice, contacts, contactsLoaded]);
  const replyDrawerActive = replyOpen && !quickSendOpen && islandMode === "expanded" && !macSwappingOut && quitToken === null;
  const replyPresence = usePresence(replyDrawerActive ? true : null, REPLY_DRAWER_EXIT_MS);
  const quickSendActive = quickSendOpen && islandMode === "expanded" && quitToken === null;
  const quickSendFocusSession = quickSendActive ? quickSendSessionRef.current : null;
  const popupNeedsFocus = replyDrawerActive || quickSendActive || Boolean(snoozeMenu?.initialFocus);

  useEffect(() => {
    // Keep focus changes ordered when one composer closes as another opens.
    popupFocusQueue = popupFocusQueue.then(() => api.setPopupFocusable(popupNeedsFocus)).catch(() => {});
  }, [popupNeedsFocus]);

  useEffect(() => () => {
    window.clearTimeout(quickSendCloseTimerRef.current);
    quickSendSessionRef.current = null;
    popupFocusQueue = popupFocusQueue.then(() => api.setPopupFocusable(false)).catch(() => {});
  }, []);

  useEffect(() => {
    if (!activeComposition()) composingInput.current = null;
  }, [quickSendActive, replyDrawerActive]);

  useEffect(() => {
    if (!quickSendActive && !replyDrawerActive) return;
    const needsKeyWindow = isTauriRuntime() && isMacPopup(layoutRef.current);
    const initialFocus = document.activeElement;
    let nativeReady = false;
    let cancelled = false;

    const focusInput = () => {
      // WebKit can receive the native response before AppKit makes the panel key.
      if (cancelled || !nativeReady || (needsKeyWindow && !document.hasFocus())) return;
      window.removeEventListener("focus", onWindowFocus);
      const input = (quickSendActive ? quickSendInputRef : replyInputRef).current;
      const focused = document.activeElement;
      if (!input || input.disabled || focused === input) return;
      if (quickSendActive) {
        if (quickSendSessionRef.current !== quickSendFocusSession || quickSendMenuOpenRef.current ||
            quickSendRef.current?.contains(focused)) return;
      } else if (focused !== document.body && focused !== initialFocus) {
        return;
      }
      input.focus({ preventScroll: true });
    };
    const onWindowFocus = () => queueMicrotask(focusInput);

    if (needsKeyWindow) window.addEventListener("focus", onWindowFocus);
    void popupFocusQueue.then(() => {
      nativeReady = true;
      focusInput();
    });
    return () => {
      cancelled = true;
      window.removeEventListener("focus", onWindowFocus);
    };
  }, [quickSendActive, quickSendFocusSession, replyDrawerActive]);

  const selectableQuickSendContacts = useMemo(
    () => quickSendSelectableContacts(contacts),
    [contacts]
  );

  // Initialize once. Sync must never choose a new recipient for an open draft.
  useEffect(() => {
    if (!quickSendOpen || quickSendTargetId || !contactsLoaded) return;
    setQuickSendTargetId(pickLastSentRecipient(contacts, instantPings, readStoredLastTarget()));
  }, [quickSendOpen, contacts, instantPings, contactsLoaded, quickSendTargetId, setQuickSendTargetId]);

  const openQuickSend = (revision: number) => {
    if (quitTokenRef.current !== null) return;
    composingInput.current = null;
    quickSendSessionRef.current = revision;
    window.clearTimeout(quickSendCloseTimerRef.current);
    setSnoozeMenu(null);
    setReplyOpen(false);
    setReplyText("");
    setActionFailed(false);
    setQuickSendMenu(null);
    setQuickSendText("");
    setQuickSendError(null);
    setQuickSendSent(false);
    setQuickSendSending(false);
    quickSendSendingRef.current = false;
    setQuickSendTargetId(
      contactsRef.current.length > 0
        ? pickLastSentRecipient(contactsRef.current, instantPingsRef.current, readStoredLastTarget())
        : ""
    );
    const wasIdle =
      modeRef.current === "closing" ||
      (activeIdRef.current === null && !quickSendOpenRef.current && !macMotionRef.current.swap);
    quickSendOpenRef.current = true;
    setQuickSendOpen(true);
    quickSendMountedRef.current = true;
    setQuickSendMounted(true);
    quickSendMeasuredRef.current = false;
    hideCompactDuringDeparture();
    setMacExpandedMounted(true);
    applyInteraction({ type: "show", autoExpand: true });
    collapsingRef.current = false;
    startedCompactRef.current = false;
    hasExpandedRef.current = true;
    modeRef.current = "expanded";
    setIslandMode("expanded");
    if (wasIdle) {
      setAnimKey((k) => k + 1);
    } else {
      macMotionRef.current.swap = null;
      macMotionRef.current.useSwapSpring = false;
      setMacSwappingOut(false);
      setMacSwapEpoch((e) => e + 1);
    }
  };

  const closeQuickSend = ({ notifyHost = true, handoffToPayload }: QuickSendCloseOptions = {}) => {
    const revision = quickSendSessionRef.current;
    if (revision === null) return;
    composingInput.current = null;
    quickSendSessionRef.current = null;
    window.clearTimeout(quickSendCloseTimerRef.current);
    setQuickSendMenu(null);
    setQuickSendError(null);
    setQuickSendSent(false);
    setQuickSendSending(false);
    quickSendSendingRef.current = false;
    quickSendOpenRef.current = false;
    setQuickSendOpen(false);
    if (notifyHost) void api.closeQuickSend(revision).catch(() => {});

    const handoff = handoffToPayload ?? sendArrivalRef.current;
    sendArrivalRef.current = undefined;
    const pending = handoff ?? activePayloadRef.current;
    if (pending) {
      quickSendMountedRef.current = false;
      setQuickSendMounted(false);
      if (handoff) {
        showReplacementRef.current(handoff);
      } else {
        const nextMode: IslandMode = pending.auto_expand ? "expanded" : "compact";
        setMacExpandedMounted(pending.auto_expand);
        applyInteraction({ type: "show", autoExpand: pending.auto_expand });
        startedCompactRef.current = !pending.auto_expand;
        hasExpandedRef.current = pending.auto_expand;
        modeRef.current = nextMode;
        setIslandMode(nextMode);
        setPayload(pending);
        setMacSwapEpoch((e) => e + 1);
      }
      return;
    }

    clearPopupInput();
    modeRef.current = "closing";
    hideCompactDuringDeparture();
    setIslandMode("closing");
    if (!isMacPopup(layoutRef.current)) {
      window.setTimeout(() => {
        if (!quickSendOpenRef.current) {
          quickSendMountedRef.current = false;
          setQuickSendMounted(false);
        }
      }, 420);
    }
  };

  openQuickSendRef.current = openQuickSend;
  closeQuickSendRef.current = closeQuickSend;

  useEffect(() => subscribeWithInitial<QuickSendState>(
    [receive => api.onPopupQuickSend(receive)],
    api.getQuickSendOpen,
    ({ revision, open }) => {
      if (revision <= quickSendEventRevisionRef.current) return;
      quickSendEventRevisionRef.current = revision;
      if (open) {
        openQuickSendRef.current(revision);
      } else {
        closeQuickSendRef.current({ notifyHost: false });
      }
    },
  ), []);

  // Live relative timestamp refresh every 30s while popup stays on screen
  useEffect(() => {
    if (!payload) return;
    setNowTick(Date.now());
    const timer = window.setInterval(() => setNowTick(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, [payload?.id]);

  // Measure message line height to choose 1-line (124px), 2-line (136px), or >2-line 2.5-line soft-fade scroll (150px)
  useLayoutEffect(() => {
    // A notice can arrive before the quick-send composer gives up its DOM.
    if (quickSendMounted) return;
    const measure = msgMeasureRef.current;
    const scroller = msgScrollRef.current;
    if (!payload || !measure) {
      setIsOverflowMsg(false);
      setScrollFade("none");
      if (!isMacPopup(layoutRef.current)) {
        expandedHRef.current = EXPANDED_SHORT.h;
        setExpandedHeight(EXPANDED_SHORT.h);
      }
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

    if (!isMacPopup(layoutRef.current)) {
      const drawer = replyOpenRef.current ? replyDrawerRef.current : null;
      const drawerMarginTop = drawer ? (Number.parseFloat(getComputedStyle(drawer).marginTop) || 0) : 0;
      const drawerH = replyOpenRef.current
        ? (drawer ? Math.ceil(drawer.offsetHeight + drawerMarginTop) : REPLY_DRAWER_FALLBACK_H)
        : 0;
      const maxH = Math.max(EXPANDED_OVERFLOW.h, stageHeight - 16);
      const finalH = Math.min(maxH, targetH + drawerH);
      expandedHRef.current = finalH;
      setExpandedHeight(finalH);
    }
    setIsOverflowMsg(overflow);

    if (scroller) {
      scroller.scrollTop = 0;
    }
    setScrollFade(overflow ? "bottom" : "none");
  }, [payload?.id, messageText, islandMode, macExpandedMounted, quickSendMounted, replyOpen, stageHeight]);

  useLayoutEffect(() => {
    if (!quickSendMounted) return;
    const measureQuickSend = () => {
      const inner = macContentRef.current;
      const qs = quickSendRef.current;
      if (!inner || !qs) return;
      const style = getComputedStyle(inner);
      const padY = (Number.parseFloat(style.paddingTop) || 0) + (Number.parseFloat(style.paddingBottom) || 0);
      const height = Math.max(QUICK_SEND_FALLBACK_H, Math.ceil(qs.offsetHeight + padY));
      measureHome();
      const maxH = Math.max(EXPANDED_OVERFLOW.h, stageHeight - 16);
      const clamped = mac ? height : Math.min(maxH, height);
      expandedHRef.current = clamped;
      setExpandedHeight(previous => previous === clamped ? previous : clamped);
      if (!quickSendMeasuredRef.current) {
        quickSendMeasuredRef.current = true;
        setQuickSendMeasuredEpoch((e) => e + 1);
      }
    };
    measureQuickSend();
    const observer = new ResizeObserver(measureQuickSend);
    if (quickSendRef.current) observer.observe(quickSendRef.current);
    if (windowsPopup && macHomeRef.current) observer.observe(macHomeRef.current);
    return () => { observer.disconnect(); measuredHome.current = null; };
  }, [mac, quickSendMounted, quickSendOpen, quickSendTargetId, quickSendError, quickSendSent, t, layout, stageHeight, windowsPopup, measureHome]);

  useLayoutEffect(() => {
    if (!mac || !macExpandedMounted || !payload || quickSendMounted) return;
    const measure = () => {
      const inner = macContentRef.current, avatar = avatarRef.current, body = bodyRef.current, message = msgMeasureRef.current;
      if (!inner || !avatar || !body || !message) return;
      // Wait for the scroll viewport class to match this message before taking
      // intrinsic row heights. Both layout passes finish before the first paint.
      if ((message.scrollHeight > 50) !== isOverflowMsg) return;
      const style = getComputedStyle(inner);
      const baseHeight = macPopupContentHeight(avatar.offsetHeight, body.offsetHeight,
        Number.parseFloat(style.paddingTop) || 0, Number.parseFloat(style.paddingBottom) || 0);
      const drawer = replyOpenRef.current ? replyDrawerRef.current : null;
      const drawerMarginTop = drawer ? (Number.parseFloat(getComputedStyle(drawer).marginTop) || 0) : 0;
      const drawerHeight = drawer ? Math.ceil(drawer.offsetHeight + drawerMarginTop) : 0;
      const height = baseHeight + drawerHeight;
      measureHome();
      expandedHRef.current = height;
      setExpandedHeight(previous => previous === height ? previous : height);
      setExpandedMeasuredId(popupIdentityKey(payload));
    };
    measure();
    const observer = new ResizeObserver(measure);
    if (avatarRef.current) observer.observe(avatarRef.current);
    if (bodyRef.current) observer.observe(bodyRef.current);
    if (replyOpen && replyDrawerRef.current) observer.observe(replyDrawerRef.current);
    if (windowsPopup && macHomeRef.current) observer.observe(macHomeRef.current);
    return () => { observer.disconnect(); measuredHome.current = null; };
  }, [mac, macExpandedMounted, quickSendMounted, payload?.id, payload?.occurrence_key, messageText, t, isOverflowMsg, layout, replyOpen, replyPresence.item, windowsPopup, measureHome]);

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
    if (isMacPopup(layoutRef.current)) { applyMacFrame(); return; }
    const isClosing = mode === "closing";
    const expH = expandedHRef.current;
    const wCompact = clamp01((w - SEED.w) / (COMPACT.w - SEED.w));
    const hCompact = clamp01((h - SEED.h) / (COMPACT.h - SEED.h));
    const compactIn = isClosing
      ? smoothstep(Math.min(wCompact, hCompact), 0.35, 0.92)
      : smoothstep(Math.min(1, wCompact * 0.45 + hCompact * 0.55), 0.24, 0.92);
    const wFromCompact = clamp01((w - COMPACT.w) / (EXPANDED_SHORT.w - COMPACT.w));
    const hFromCompact = clamp01((h - COMPACT.h) / Math.max(1, expH - COMPACT.h));
    const morphProgress = isClosing ? Math.min(wFromCompact, hFromCompact)
      : Math.min(1, wFromCompact * 0.42 + hFromCompact * 0.58);
    const wings = cameraWingsRef.current;
    const cameraCycle = wings && startedCompactRef.current;
    const contracting = mode === "compact" && collapsingRef.current;
    const cameraAlpha = cameraCycle && !(isClosing && hasExpandedRef.current)
      ? compactIn * ((mode === "compact" && !contracting) || isClosing ? 1 : 1 - smoothstep(hFromCompact, 0.02, 0.44)) : 0;
    const mainAlpha = cameraCycle ? ((mode === "compact" && !contracting) || (isClosing && !hasExpandedRef.current) ? 0
      : smoothstep(hFromCompact, 0.02, 0.44)) : 1;
    const peek = clamp01(springsRef.current.peek.pos);
    const growWidth = interactionMetricsRef.current.growWidth * peek;
    const growHeight = interactionMetricsRef.current.growHeight * peek;
    const plain = layoutRef.current.shape === "plain";
    const compact = compactSizeRef.current;
    const displayWidth = plain ? w <= COMPACT.w ? w / COMPACT.w * compact.w
      : compact.w + (w - COMPACT.w) * (EXPANDED_SHORT.w - compact.w) / (EXPANDED_SHORT.w - COMPACT.w) : w;
    const displayHeight = plain ? h <= COMPACT.h ? h / COMPACT.h * compact.h
      : compact.h + (h - COMPACT.h) * (expH - compact.h) / Math.max(1, expH - COMPACT.h) : h;
    const displayRadius = plain ? compact.r + (EXPANDED_SHORT.r - compact.r) * morphProgress : r;
    const contour = wingMetricsRef.current;
    const reference = contour && (plain || layoutRef.current.camera_width > 0)
      ? { top: contour.topRadius + (contour.expandedTop - contour.topRadius) * morphProgress,
          bottom: contour.radius + (contour.expandedBottom - contour.radius) * morphProgress } : undefined;
    const fallback = !wings && layoutRef.current.camera_width > 0
      && (mode === "compact" || (isClosing && !hasExpandedRef.current));
    const pathD = buildPopupShellPath(fallback ? "floating" : layoutRef.current.shape, CENTER_X, displayWidth + growWidth,
      displayHeight + growHeight, displayRadius, ear,
      fallback ? compactFallbackTop(layoutRef.current, floatingTopRef.current) : floatingTopRef.current,
      fallback ? 0 : layoutRef.current.top_inset, reference);
    const wingPath = wings ? buildCameraCompactPath(layoutRef.current, wings, compactIn, contour?.topRadius ?? COMPACT.ear,
      { width: growWidth, height: growHeight, stageWidth: STAGE_W }, wingMetricsRef.current?.radius) : "";
    if (mainShellRef.current) mainShellRef.current.style.opacity = String(mainAlpha);
    if (cameraShellRef.current) cameraShellRef.current.style.opacity = String(cameraAlpha);
    if (cameraPathRef.current) cameraPathRef.current.setAttribute("d", wingPath);

    if (fillPathRef.current) fillPathRef.current.setAttribute("d", pathD);
    if (rimPathRef.current) {
      rimPathRef.current.setAttribute("d", pathD);
      // Subtle specular rim boost during high-velocity morph
      rimPathRef.current.style.opacity = String(
        Math.min(1, 0.8 + speedNorm * 0.35)
      );
    }
    if (clipPathRef.current) clipPathRef.current.setAttribute("d", mainAlpha > 0 ? `${pathD} ${wingPath}` : wingPath);
    if (svgShellRef.current) {
      svgShellRef.current.style.opacity = String(shellOpacity);
    }

    // Pure GPU-composited multi-layer Apple shadow scaling
    const sx = clamp01(w / EXPANDED_SHORT.w);
    const sy = clamp01(h / expH);
    const shadowAlpha = shellOpacity * Math.min(1, sy * 1.35) * mainAlpha;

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
    if (compactRef.current) {
      if (wings) {
        compactRef.current.style.opacity = String(cameraAlpha);
        compactRef.current.style.transform = "none";
        applyOpticalBlur(compactRef.current, 0);
      } else if (!startedCompactRef.current || (isClosing && hasExpandedRef.current)) {
        compactRef.current.style.opacity = "0";
        applyOpticalBlur(compactRef.current, 0);
      } else if ((mode === "compact" && !contracting) || (isClosing && !hasExpandedRef.current)) {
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

  useLayoutEffect(() => {
    const style = getComputedStyle(document.documentElement);
    const readTime = (name: string) => {
      const match = /^([\d.]+)(ms|s)$/.exec(style.getPropertyValue(name).trim());
      return match ? Number(match[1]) * (match[2] === "s" ? 1000 : 1) : 0;
    };
    setWingMetrics(readCameraWingMetrics(style));
    interactionMetricsRef.current = readPopupInteractionMetrics(style);
    macInteractionMetricsRef.current = readPopupInteractionMetrics(style, true);
    springMetricsRef.current = readPopupSpringMetrics(style);
    macContentMetricsRef.current = {
      duration: readTime("--island-content-duration"),
      exitDuration: readTime("--island-content-exit-duration"),
      compactEnterDuration: readTime("--island-compact-enter-duration"),
      swapOutDuration: readTime("--island-swap-out-duration"),
      swapInDuration: readTime("--island-swap-in-duration"),
      scale: Number.parseFloat(style.getPropertyValue("--island-content-closed-scale")) || 1,
      swapScale: Number.parseFloat(style.getPropertyValue("--island-swap-closed-scale")) || 1,
      homeBlur: Number.parseFloat(style.getPropertyValue("--island-home-closed-blur")) || 0,
      headerBlur: Number.parseFloat(style.getPropertyValue("--island-header-closed-blur")) || 0,
      swapBlur: Number.parseFloat(style.getPropertyValue("--island-swap-blur")) || 0,
      wingShift: Number.parseFloat(style.getPropertyValue("--island-compact-wing-shift")) || 0,
      previewRatio: Number.parseFloat(style.getPropertyValue("--island-macos-hover-grow-max-ratio")) || 0,
    };
  }, []);

  useLayoutEffect(() => {
    if (!payload || !wingMetrics || quickSendMounted) return;
    if (!senderLabelRef.current || !noticeLabelRef.current) return;
    // Measure unscaled intrinsic widths even if a compact transform was active.
    const compactEl = compactRef.current;
    const savedTransform = compactEl?.style.transform ?? "";
    if (compactEl && savedTransform && savedTransform !== "none") compactEl.style.transform = "none";
    const textWidth = (element: HTMLElement) => {
      const range = document.createRange();
      range.selectNodeContents(element);
      return Math.ceil(Math.max(element.scrollWidth, range.getBoundingClientRect().width));
    };
    const next = {
      left: wingMetrics.avatar + wingMetrics.leftGap + textWidth(senderLabelRef.current) + 2 * wingMetrics.padding,
      right: wingMetrics.dot + wingMetrics.rightGap + textWidth(noticeLabelRef.current) + 2 * wingMetrics.padding,
    };
    if (compactEl && savedTransform && savedTransform !== "none") compactEl.style.transform = savedTransform;
    setCompactContent(previous => previous?.left === next.left && previous.right === next.right ? previous : next);
    setCompactMeasuredId(popupIdentityKey(payload));
  }, [payload, queuedRemaining, wingMetrics, layout, quickSendMounted, t]);

  useEffect(() => {
    const state = interactionRef.current;
    if (!activeIdRef.current || modeRef.current === "closing") return;
    const opening = state.hovered && !state.expanded && !isMacPopup(layoutRef.current);
    const closing = !state.hovered && state.expanded && !isMacPopup(layoutRef.current) && state.source === "hover" && !replyOpenRef.current;
    if (!opening && !closing) return;
    const timer = window.setTimeout(() => applyInteraction({ type: opening ? "hover-open" : "hover-close" }),
      opening ? interactionMetricsRef.current.openDelay : interactionMetricsRef.current.closeDelay);
    return () => window.clearTimeout(timer);
  }, [interaction, actionPending, snoozeMenuPresence.item, replyOpen, payload?.id]);

  useEffect(() => {
    const unsubscribe = subscribeWithInitial<boolean>([
      receive => api.onPopupCollapseRequested(() => receive(true)),
    ], async () => false, requested => {
      if (!requested || ignoreComposingOutsideClick()) return;
      if (quickSendOpenRef.current) {
        if (quickSendMenuOpenRef.current) setQuickSendMenu(null);
        else closeQuickSendRef.current();
        return;
      }
      if (menuBlockedRef.current) setSnoozeMenu(null);
      else {
        if (replyOpenRef.current) setReplyOpen(false);
        applyInteraction({ type: "collapse" });
      }
    });
    const onOutside = (event: MouseEvent) => {
      if (modeRef.current === "closing" || ignoreComposingOutsideClick()) return;
      if (isMacPopup(layoutRef.current)) {
        const rect = stageRef.current?.getBoundingClientRect();
        if (rect && pointInsidePopup({ x: event.clientX - rect.x, y: event.clientY - rect.y, inside_window: true })) return;
      } else {
        const target = event.target;
        if (target instanceof Element && target.closest(".dp-island-inner,.dp-island-compact,[data-camera-wing],.dp-island-menu")) return;
      }
      if (quickSendOpenRef.current) {
        if (quickSendMenuOpenRef.current) setQuickSendMenu(null);
        else closeQuickSendRef.current();
        return;
      }
      if (replyOpenRef.current) setReplyOpen(false);
      applyInteraction({ type: "collapse" });
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || isComposerImeKey(event)) return;
      if (quickSendOpenRef.current && !quickSendSendingRef.current) {
        event.preventDefault();
        event.stopPropagation();
        if (quickSendMenuOpenRef.current) {
          setQuickSendMenu(null);
          quickSendTargetBtnRef.current?.focus();
        } else closeQuickSendRef.current();
        return;
      }
      if (modeRef.current === "expanded"
        && !actionPendingRef.current && !menuBlockedRef.current) {
        if (replyOpenRef.current) {
          event.preventDefault();
          event.stopPropagation();
          setReplyOpen(false);
          return;
        }
        event.preventDefault();
        applyInteraction({ type: "collapse" });
      }
    };
    document.addEventListener("mousedown", onOutside, true);
    window.addEventListener("keydown", onKey, true);
    return () => { unsubscribe(); document.removeEventListener("mousedown", onOutside, true); window.removeEventListener("keydown", onKey, true); };
  }, []);

  useLayoutEffect(() => {
    layoutRef.current = layout;
    cameraWingsRef.current = cameraWings;
    compactSizeRef.current = compactSize;
    wingMetricsRef.current = wingMetrics;
    floatingTopRef.current = Number.parseFloat(
      getComputedStyle(document.documentElement).getPropertyValue("--island-floating-top")
    ) || 0;
    const { w, h, r, ear } = springsRef.current;
    applyFrameToDom(w.pos, h.pos, r.pos, ear.pos, activeIdRef.current ? 1 : 0, modeRef.current, 0);
  }, [layout, cameraWings, compactSize, wingMetrics, macExpandedMounted]);

  useEffect(() => subscribeWithInitial<PopupPointer | null>(
    [receive => api.onPopupClick(receive)], async () => null, pointer => {
      if (pointer) handlePopupClick(pointer);
    },
  ), []);

  useEffect(() => subscribeWithInitial<PopupPointer | null>(
    [receive => api.onPopupPointer(receive)], async () => null, pointer => {
      if (!pointer || !isMacPopup(layoutRef.current)) return;
      nativePointerRef.current = pointer;
      nativeHoverAuthorityRef.current = true;
      reconcileNativePointer();
    },
  ), []);

  useEffect(() => subscribeWithInitial(
    [api.onPopupLayoutChanged], api.getPopupLayout, next => { setLayout(next); setLayoutReady(true); },
    undefined, windowsPopup ? 500 : undefined,
  ), [windowsPopup]);

  // Let the host release a pending delivery as soon as the newly shown
  // WebView can run frames. Message ownership and the timeout stay native.
  useEffect(() => {
    if (!windowsPopup) return;
    let frame = 0;
    const unsubscribe = subscribeWithInitial<number | null>(
      [receive => api.onPopupPrepare(receive)], async () => null, ticket => {
        if (ticket === null) return;
        cancelAnimationFrame(frame);
        frame = requestAnimationFrame(() => {
          if (document.hidden || !wingMetricsRef.current || layoutRef.current.shape !== "plain" || quitTokenRef.current !== null) return;
          void api.popupFrameReady(ticket).catch(() => {});
        });
      },
    );
    return () => { unsubscribe(); cancelAnimationFrame(frame); };
  }, [windowsPopup]);

  useEffect(() => {
    const query = window.matchMedia("(prefers-reduced-motion: reduce)");
    const onChange = () => setReduceMotion(query.matches);
    query.addEventListener("change", onChange);
    return () => query.removeEventListener("change", onChange);
  }, []);

  useEffect(() => {
    document.body.classList.add("dp-popup-body");
    applyFrameToDom(COLLAPSED.w, 0, COLLAPSED.r, 0, 0, "closing", 0);

    const triggerPopup = (next: PopupPayload) => {
      if (quitTokenRef.current !== null) return;
      if (quickSendOpenRef.current) {
        if (quickSendSendingRef.current) {
          sendArrivalRef.current = next;
          return;
        }
        // Keep Quick-Send undisturbed while the user is composing; hand off seamlessly on close.
        sendArrivalRef.current = undefined;
        activeIdRef.current = next.id;
        activePayloadRef.current = next;
        setLiveQueuedRemaining(next.queued_remaining ?? 0);
        setPayload(next);
        return;
      }
      if (quickSendMountedRef.current) {
        // The arriving notice interrupts the close, so departure can no longer unmount the composer.
        quickSendMountedRef.current = false;
        setQuickSendMounted(false);
      }
      setActionFailed(false);
      const reference = isMacPopup(layoutRef.current);
      const motion = macMotionRef.current;

      if (reference) {
        if (motion.swap && samePopupNotification(motion.swap.next, next)) {
          motion.swap.next = next;
          return;
        }
        const wasOpen = modeRef.current !== "closing" && (activeIdRef.current !== null || motion.swap !== null);
        if (wasOpen && !motion.swap && samePopupNotification(activePayloadRef.current, next)) {
          activePayloadRef.current = next;
          setLiveQueuedRemaining(next.queued_remaining ?? 0);
          setPayload(next);
          return;
        }

        if (wasOpen) {
          const reduced = prefersReducedMotion();
          setSnoozeMenu(null);

          // Expanded notification handled -> morph seamlessly in place to the next queued item.
          if (modeRef.current === "expanded") {
            hideCompactDuringDeparture();
            setMacExpandedMounted(true);
            applyInteraction({ type: "show", autoExpand: true });
            startedCompactRef.current = false;
            hasExpandedRef.current = true;
            if (reduced) {
              motion.swap = null;
              setMacSwappingOut(false);
              activeIdRef.current = next.id;
              activePayloadRef.current = next;
              setLiveQueuedRemaining(next.queued_remaining ?? 0);
              setPayload(next);
              return;
            }
            if (motion.swap && motion.swap.phase === "out") {
              motion.swap.next = next;
              return;
            }
            activeIdRef.current = null;
            setMacSwappingOut(true);
            const now = performance.now();
            motion.swap = {
              kind: "expanded", next, phase: "out", startedAt: now,
              fromAlpha: Math.max(0.01, motion.content), committed: false, inStartedAt: 0,
            };
            if (motion.springPose) {
              applyMacPopupSpringImpulse(motion.springPose, { width: -64, left: 32, height: -56 });
            }
            motion.useSwapSpring = true;
            motion.lastTime = now;
            setMacSwapEpoch(e => e + 1);
            return;
          }

          // Compact notification receiving a fresh auto-expanding item -> bloom directly from current pose.
          if (next.auto_expand) {
            clearPopupInput();
            hideCompactDuringDeparture();
            setMacExpandedMounted(true);
            applyInteraction({ type: "show", autoExpand: true });
            collapsingRef.current = false;
            startedCompactRef.current = false;
            hasExpandedRef.current = true;
            modeRef.current = "expanded";
            setIslandMode("expanded");
            if (!reduced && motion.content > 0.05) {
              activeIdRef.current = null;
              setMacSwappingOut(true);
              const now = performance.now();
              motion.swap = {
                kind: "bloom", next, phase: "out", startedAt: now,
                fromAlpha: motion.content, committed: false, inStartedAt: 0,
              };
              motion.useSwapSpring = false;
              motion.lastTime = now;
              setMacSwapEpoch(e => e + 1);
              return;
            }
            motion.swap = null;
            motion.useSwapSpring = false;
            motion.content = 0;
            motion.contentFrom = 0;
            motion.contentTarget = 0;
            motion.compactReveal = 0;
            motion.compactRevealFrom = 0;
            motion.compactRevealTarget = 0;
            setMacSwappingOut(false);
            activeIdRef.current = next.id;
            activePayloadRef.current = next;
            setLiveQueuedRemaining(next.queued_remaining ?? 0);
            setPayload(next);
            setMacSwapEpoch(e => e + 1);
            return;
          }

          // Compact notification receiving a fresh compact item -> ~350ms elastic in-place pinch-morph.
          applyInteraction({ type: "show", autoExpand: false });
          collapsingRef.current = false;
          startedCompactRef.current = true;
          hasExpandedRef.current = false;
          modeRef.current = "compact";
          setIslandMode("compact");
          if (reduced) {
            motion.swap = null;
            setMacSwappingOut(false);
            activeIdRef.current = next.id;
            activePayloadRef.current = next;
            setLiveQueuedRemaining(next.queued_remaining ?? 0);
            setPayload(next);
            return;
          }
          if (motion.swap && motion.swap.kind === "compact" && motion.swap.phase === "out") {
            motion.swap.next = next;
            return;
          }
          activeIdRef.current = null;
          const now = performance.now();
          motion.swap = {
            kind: "compact", next, phase: "out", startedAt: now,
            fromAlpha: motion.content > 0.05 ? 0 : Math.max(0.01, motion.compactReveal),
            committed: false, inStartedAt: 0,
          };
          motion.contentFrom = motion.content;
          motion.useSwapSpring = true;
          motion.lastTime = now;
          setMacSwapEpoch(e => e + 1);
          return;
        }

        // Fresh arrival from idle (or rebounding from mid-closing).
        clearPopupInput();
        hideCompactDuringDeparture();
        motion.swap = null;
        motion.useSwapSpring = false;
        setMacSwappingOut(false);
        activeIdRef.current = next.id;
        activePayloadRef.current = next;
        setLiveQueuedRemaining(next.queued_remaining ?? 0);
        const initialMode: IslandMode = next.auto_expand ? "expanded" : "compact";
        setMacExpandedMounted(next.auto_expand);
        applyInteraction({ type: "show", autoExpand: next.auto_expand });
        collapsingRef.current = false;
        startedCompactRef.current = !next.auto_expand;
        hasExpandedRef.current = next.auto_expand;
        modeRef.current = initialMode;
        setIslandMode(initialMode);
        setPayload(next);
        setAnimKey((k) => k + 1);
        return;
      }

      const wasOpen = modeRef.current !== "closing" && activeIdRef.current !== null;
      const isSequentialNext = wasOpen && activeIdRef.current !== next.id;
      activeIdRef.current = next.id;
      activePayloadRef.current = next;
      setLiveQueuedRemaining(next.queued_remaining ?? 0);

      if (isSequentialNext && modeRef.current === "expanded") {
        // Keep the open queue, but never inherit the preceding message's hover-close deadline.
        applyInteraction({ type: "show", autoExpand: true });
        // Keep the island gracefully open while seamlessly morphing to the next queued message!
        springsRef.current.w.vel += 48; springsRef.current.h.vel += 38;
        setPayload(next);
        setSwapKey((k) => k + 1);
        return;
      }

      const initialMode: IslandMode = next.auto_expand ? "expanded" : "compact";
      // Geometry can arrive in the same batch as this payload; do not let an
      // earlier layout ref suppress the initial Mac full-content mount.
      setMacExpandedMounted(next.auto_expand);
      applyInteraction({ type: "show", autoExpand: next.auto_expand });
      collapsingRef.current = false;
      startedCompactRef.current = !next.auto_expand;
      hasExpandedRef.current = next.auto_expand;
      modeRef.current = initialMode;
      setIslandMode(initialMode);
      setPayload(next);
      setAnimKey((k) => k + 1);
    };

    showReplacementRef.current = triggerPopup;
    const unsubscribe = subscribeWithInitial<PopupPayload | null>([
      receive => api.onPopupTriggered(receive),
      receive => api.onPopupDismissed(() => receive(null)),
    ], api.getActivePopup, next => {
      if (next) triggerPopup(next);
      else {
        pendingReplacementRef.current = null;
        activePayloadRef.current = null;
        sendArrivalRef.current = quickSendSendingRef.current ? null : undefined;
        setLiveQueuedRemaining(null);
        setSnoozeMenu(null);
        activeIdRef.current = null;
        if (quickSendOpenRef.current) return;
        clearPopupInput();
        macMotionRef.current.swap = null;
        macMotionRef.current.useSwapSpring = false;
        setMacSwappingOut(false);
        applyInteraction({ type: "show", autoExpand: false });
        modeRef.current = "closing";
        hideCompactDuringDeparture();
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
    if (!payload && !quickSendMounted) return;
    // A startup trigger can beat popup_layout. The temporary notch fallback
    // must not consume the Windows plain-screen spring's first animation key.
    if (windowsPopup && !layoutReady) return;

    if (isMacPopup(layoutRef.current)) {
      // Mac drives all geometry & weights with a shared-parameter continuous-velocity
      // analytical spring so interrupts bend smoothly without freezing or long tails.
      const motion = macMotionRef.current;
      const closing = modeRef.current === "closing";
      const payloadKey = popupIdentityKey(payload);
      // Both layout passes finish before this effect: never start with fallback
      // widths/heights and then switch endpoints halfway through the arrival.
      if (quickSendMounted) {
        if (!layoutReady || !wingMetricsRef.current || (!closing && !quickSendMeasuredRef.current)) return;
      } else if (!layoutReady || !wingMetricsRef.current || compactMeasuredId !== payloadKey
        || (!closing && modeRef.current === "expanded" && expandedMeasuredId !== payloadKey)) return;
      const fresh = animKey !== lastAnimKeyRef.current;
      const target = closing ? (motion.pose?.expanded ?? motion.pos) : modeRef.current === "expanded" ? 1 : 0;
      const frames = macPopupFrames(layoutRef.current, compactSizeRef.current, cameraWingsRef.current, wingMetricsRef.current,
        STAGE_W, EXPANDED_SHORT.w, expandedHRef.current, floatingTopRef.current, EXPANDED_SHORT.r);
      const nowInit = performance.now();
      if (fresh) {
        lastAnimKeyRef.current = animKey;
        const rebounding = motion.initialized && motion.springPose && motion.pose && motion.pose.presence > 0.02;
        if (!rebounding) {
          const originPose: MacPopupPose = { frame: frames.origin, expanded: target, presence: 0, preview: 0 };
          motion.springPose = createMacPopupSpringPose(originPose);
          motion.pose = originPose;
        }
        Object.assign(motion, {
          initialized: true, pos: motion.pose?.expanded ?? target, vel: 0,
          content: 0, contentFrom: 0, contentTarget: 0, contentStarted: nowInit, contentDuration: 0,
          compactReveal: target === 0 ? 1 : 0, compactRevealFrom: target === 0 ? 1 : 0,
          compactRevealTarget: target === 0 ? 1 : 0, compactRevealStarted: nowInit, compactRevealDuration: 0,
          opening: false, peek: { pos: motion.pose?.preview ?? 0, vel: 0 },
          presence: { pos: motion.pose?.presence ?? 0, vel: 0 }, closing: false,
          goal: null, flightProgress: { pos: 0, vel: 0 }, lastTime: nowInit,
        });
      }
      if (!motion.pose || !motion.springPose) return;
      const springPose = motion.springPose;
      const metrics = macContentMetricsRef.current;
      const swap = motion.swap;
      const contentTarget = !closing && target === 1 ? 1 : 0;
      const peekTarget = !closing && target === 0 && !swap && interactionRef.current.hovered ? 1 : 0;
      const goal: MacPopupPose = {
        frame: closing
          ? frames.origin
          : swap && swap.kind === "compact" && swap.phase === "out"
          ? macPopupPinchFrame(frames, layoutRef.current)
          : macPopupFrameAt(frames, target, {
              progress: peekTarget, width: macInteractionMetricsRef.current.growWidth,
              height: macInteractionMetricsRef.current.growHeight, stageWidth: STAGE_W,
              maxWidthRatio: metrics.previewRatio,
            }),
        expanded: target, presence: closing ? 0 : 1, preview: peekTarget,
      };
      if (!motion.goal || !sameMacPopupPose(motion.goal, goal)) {
        motion.goal = goal;
        motion.flightProgress = { pos: 0, vel: 0 };
        motion.lastTime = nowInit;
      }
      motion.closing = closing;
      if (!swap && motion.contentTarget !== contentTarget) {
        motion.contentFrom = motion.content;
        motion.contentTarget = contentTarget;
        motion.contentStarted = nowInit;
        motion.contentDuration = contentTarget === 1 ? metrics.duration : (metrics.exitDuration || metrics.duration);
        motion.opening = contentTarget === 1;
        if (contentTarget === 1 || closing) {
          motion.compactReveal = 0;
          motion.compactRevealFrom = 0;
          motion.compactRevealTarget = 0;
        } else if (motion.content > 0) {
          // Collapsing expanded -> compact: keep compact hidden until full content clears to 0.
          motion.compactReveal = 0;
          motion.compactRevealFrom = 0;
          motion.compactRevealTarget = 0;
        }
      }
      const syncPose = () => {
        const pose = poseFromMacPopupSpring(springPose, frames.rounded);
        motion.pose = pose;
        motion.pos = pose.expanded;
        motion.presence.pos = pose.presence;
        motion.peek.pos = pose.preview;
      };
      const shrinkingInExpanded = !closing && !swap && !motion.useSwapSpring
        && target === 1 && motion.pose.expanded >= 0.95
        && goal.frame.height < motion.pose.frame.height - 2;
      const spring = closing
        ? springMetricsRef.current.close
        : (swap || motion.useSwapSpring)
        ? (springMetricsRef.current.swap ?? springMetricsRef.current.open)
        : shrinkingInExpanded
        ? springMetricsRef.current.close
        : target === 1
        ? springMetricsRef.current.open
        : (motion.pose.expanded > 0.01 && target === 0)
        ? springMetricsRef.current.close
        : springMetricsRef.current.interaction;
      if (reduceMotion || !spring) {
        if (motion.swap && !motion.swap.committed) {
          const next = motion.swap.next;
          motion.swap = null;
          setMacSwappingOut(false);
          activeIdRef.current = next.id;
          activePayloadRef.current = next;
          setLiveQueuedRemaining(next.queued_remaining ?? 0);
          setPayload(next);
          return;
        }
        motion.swap = null;
        motion.useSwapSpring = false;
        setMacSwappingOut(false);
        snapMacPopupSpringPose(springPose, goal);
        motion.flightProgress = { pos: 1, vel: 0 };
        syncPose();
        motion.content = contentTarget;
        motion.compactReveal = !closing && target === 0 ? 1 : 0;
        motion.compactRevealTarget = motion.compactReveal;
        if (!contentTarget) setMacExpandedMounted(false);
        applyMacFrame();
        if (closing) completeMacDeparture();
        return;
      }
      let frameId = 0, cancelled = false;
      const tick = (now: number) => {
        if (cancelled) return;
        const dt = Math.max(0, (now - motion.lastTime) / 1000);
        motion.lastTime = now;
        advanceMacPopupSpringPose(springPose, goal, spring.stiffness, spring.damping, dt);
        advanceMacPopupSpring(motion.flightProgress, 1, spring.stiffness, spring.damping, dt);
        syncPose();

        const activeSwap = motion.swap;
        if (activeSwap) {
          const swapOutDur = Math.max(1, metrics.swapOutDuration || 120);
          const swapInDur = Math.max(1, metrics.swapInDuration || 220);
          if (activeSwap.phase === "out") {
            const p = referenceSmoothProgress(now - activeSwap.startedAt, swapOutDur);
            if (activeSwap.kind === "compact") {
              if (motion.content > 0) {
                motion.content = Math.max(0, motion.contentFrom * (1 - p));
                motion.compactReveal = 0;
              } else {
                motion.compactReveal = activeSwap.fromAlpha * (1 - p);
              }
            } else {
              motion.content = activeSwap.fromAlpha * (1 - p);
              motion.compactReveal = 0;
            }
            if (p >= 1) {
              motion.content = 0;
              motion.compactReveal = 0;
              activeSwap.phase = "in";
              activeSwap.committed = false;
              activeSwap.inStartedAt = 0;
              const next = activeSwap.next;
              activeIdRef.current = next.id;
              activePayloadRef.current = next;
              setLiveQueuedRemaining(next.queued_remaining ?? 0);
              setMacSwappingOut(false);
              if (activeSwap.kind === "compact" && macExpandedMounted) setMacExpandedMounted(false);
              setPayload(next);
            }
          } else {
            const nextKey = popupIdentityKey(activeSwap.next);
            const ready = samePopupNotification(payload, activeSwap.next)
              && compactMeasuredId === nextKey
              && (activeSwap.kind === "compact" || expandedMeasuredId === nextKey);
            if (!ready) {
              motion.content = 0;
              motion.compactReveal = 0;
            } else {
              if (!activeSwap.committed) {
                activeSwap.committed = true;
                activeSwap.inStartedAt = now;
                motion.flightProgress = { pos: 0, vel: 0 };
              }
              const p = referenceSmoothProgress(now - activeSwap.inStartedAt, swapInDur);
              if (activeSwap.kind === "compact") {
                motion.content = 0;
                motion.compactReveal = p;
              } else {
                motion.content = p;
                motion.compactReveal = 0;
              }
              if (p >= 1) {
                motion.swap = null;
                motion.content = activeSwap.kind === "compact" ? 0 : 1;
                motion.contentFrom = motion.content;
                motion.contentTarget = motion.content;
                motion.compactReveal = activeSwap.kind === "compact" ? 1 : 0;
                motion.compactRevealFrom = motion.compactReveal;
                motion.compactRevealTarget = motion.compactReveal;
              }
            }
          }
        } else {
          const tContent = referenceSmoothProgress(now - motion.contentStarted, motion.contentDuration || metrics.duration);
          motion.content = motion.contentFrom + (motion.contentTarget - motion.contentFrom) * tContent;
          if (contentTarget === 0 && tContent >= 1) {
            motion.content = 0;
            if (macExpandedMounted) setMacExpandedMounted(false);
            if (!closing && target === 0 && motion.compactRevealTarget !== 1) {
              motion.compactRevealFrom = motion.compactReveal;
              motion.compactRevealTarget = 1;
              motion.compactRevealStarted = now;
              motion.compactRevealDuration = metrics.compactEnterDuration || 150;
            }
          }
          if (!closing && target === 0 && motion.content <= 0) {
            if (motion.compactRevealTarget !== 1) {
              motion.compactReveal = 1;
              motion.compactRevealFrom = 1;
              motion.compactRevealTarget = 1;
            } else if (motion.compactReveal < 1) {
              const tCompact = referenceSmoothProgress(now - motion.compactRevealStarted, motion.compactRevealDuration || 150);
              motion.compactReveal = motion.compactRevealFrom + (1 - motion.compactRevealFrom) * tCompact;
              if (tCompact >= 1) motion.compactReveal = 1;
            }
          } else {
            motion.compactReveal = 0;
          }
        }

        applyMacFrame();
        const swapPending = Boolean(motion.swap);
        const contentDone = Math.abs(motion.content - contentTarget) <= 0.001;
        const compactDone = closing || target !== 0 || (motion.content <= 0 && motion.compactReveal >= 0.999);
        const settled = !swapPending && contentDone && compactDone && macPopupSpringSettled(springPose, goal, closing);
        if (settled) {
          snapMacPopupSpringPose(springPose, goal);
          motion.flightProgress = { pos: 1, vel: 0 };
          motion.useSwapSpring = false;
          syncPose();
          motion.content = contentTarget;
          if (!closing && target === 0 && motion.content <= 0) {
            motion.compactReveal = 1;
            motion.compactRevealTarget = 1;
          }
          applyMacFrame();
          if (closing) completeMacDeparture();
        } else {
          frameId = requestAnimationFrame(tick);
        }
      };
      applyMacFrame();
      frameId = requestAnimationFrame(tick);
      return () => { cancelled = true; cancelAnimationFrame(frameId); };
    }

    if (reduceMotion) {
      const mode = modeRef.current;
      const target = mode === "closing" ? COLLAPSED : mode === "compact" ? COMPACT
        : { ...EXPANDED_SHORT, h: expandedHRef.current };
      lastAnimKeyRef.current = animKey;
      springsRef.current = {
        w: { pos: target.w, vel: 0 }, h: { pos: target.h, vel: 0 },
        r: { pos: target.r, vel: 0 }, ear: { pos: target.ear, vel: 0 },
        peek: { pos: interactionRef.current.hovered && !interactionRef.current.expanded ? 1 : 0, vel: 0 },
      };
      applyFrameToDom(target.w, target.h, target.r, target.ear, mode === "closing" ? 0 : 1, mode, 0);
      return;
    }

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
        peek: { pos: 0, vel: 0 },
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
        const peekTarget = interactionRef.current.hovered && !interactionRef.current.expanded ? 1 : 0;
        const mac = layoutRef.current.shape === "plain" || layoutRef.current.camera_width > 0;
        const spring = mac ? isClosing || (mode === "compact" && collapsingRef.current) ? springMetricsRef.current.close
          : mode === "compact" ? springMetricsRef.current.interaction : springMetricsRef.current.open : null;
        const peekSpring = mac ? springMetricsRef.current.interaction : null;

        const subDt = dt / 2;
        for (let i = 0; i < 2; i++) {
          stepSpring(sp.peek, peekTarget, peekSpring?.stiffness ?? 300, peekSpring?.damping ?? 23, subDt);
          if (spring) {
            stepSpring(sp.w, target.w, spring.stiffness, spring.damping, subDt);
            stepSpring(sp.h, target.h, spring.stiffness, spring.damping, subDt);
            stepSpring(sp.r, target.r, spring.stiffness, spring.damping, subDt);
            stepSpring(sp.ear, target.ear, spring.stiffness, spring.damping, subDt);
          } else if (isClosing) {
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
          Math.abs(sp.h.vel) < 0.35 && Math.abs(sp.peek.pos - peekTarget) < 0.002 && Math.abs(sp.peek.vel) < 0.01;

        if (!settled) {
          rafId = requestAnimationFrame(tick);
        } else {
          sp.peek.pos = peekTarget;
          sp.peek.vel = 0;
          if (mode === "compact") collapsingRef.current = false;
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
  }, [payload, animKey, islandMode, expandedHeight, reduceMotion, interaction, macExpandedMounted, layoutReady, compactMeasuredId, expandedMeasuredId, quitToken, macGeometry, macSwapEpoch, quickSendMounted, quickSendOpen, quickSendMeasuredEpoch, windowsPopup]);

  const handleExpandFromCompact = () => {
    applyInteraction({ type: "click" });
  };

  const toggleSnoozeMenu = (initialFocus?: "first" | "last") => {
    if (snoozeMenu) {
      setSnoozeMenu(null);
      return;
    }
    setReplyOpen(false);
    const stage = stageRef.current;
    const split = snoozeSplitRef.current;
    if (!stage || !split) return;
    const sr = stage.getBoundingClientRect();
    const br = split.getBoundingClientRect();
    // 优先覆盖在按钮上向下展开（macOS 弹出菜单习惯）；舞台高度不足时整体上移并改为向上弹出，不越出窗口
    const anchorTop = br.top - sr.top;
    const menuHeight = popupMenuHeight(updateNotice ? UPDATE_REMIND_DAYS.length : SNOOZE_OPTIONS.length);
    const maxTop = stageHeight - menuHeight - SNOOZE_MENU_EDGE;
    const flipUp = anchorTop > maxTop;
    const top = Math.max(8, Math.min(anchorTop, maxTop));
    setSnoozeMenu({ top, right: sr.right - br.right, flipUp, initialFocus });
  };

  const toggleQuickSendMenu = (focus: "first" | "last" | "selected" = "selected") => {
    if (quickSendMenu) {
      setQuickSendMenu(null);
      requestAnimationFrame(() => quickSendInputRef.current?.focus());
      return;
    }
    const stage = stageRef.current;
    const btn = quickSendTargetBtnRef.current;
    if (!stage || !btn) return;
    const sr = stage.getBoundingClientRect();
    const br = btn.getBoundingClientRect();
    const rowCount = Math.max(1, selectableQuickSendContacts.length || contacts.length);
    const estH = Math.min(QUICK_SEND_MENU_MAX_H, rowCount * 32 + 10);
    const belowTop = br.bottom - sr.top + 6;
    const maxTop = stageHeight - estH - SNOOZE_MENU_EDGE;
    const flipUp = belowTop > maxTop && br.top - sr.top > estH + 8;
    const top = flipUp ? Math.max(8, br.top - sr.top - estH - 6) : Math.max(8, Math.min(belowTop, maxTop));
    const left = Math.max(12, Math.min(br.left - sr.left, STAGE_W - 220));
    quickSendMenuEntry.current = focus;
    setQuickSendMenu({ top, left, flipUp });
  };

  const handleSelectQuickSendTarget = (contactId: string) => {
    setQuickSendTargetId(contactId);
    setQuickSendError(null);
    setQuickSendMenu(null);
    requestAnimationFrame(() => quickSendInputRef.current?.focus());
  };

  const handleQuickSendSubmit = async () => {
    const trimmed = quickSendText.trim();
    const revision = quickSendSessionRef.current;
    if (!trimmed || revision === null || quickSendSendingRef.current || quickSendSent || quitTokenRef.current !== null) {
      return;
    }
    if (recipientTokensRef.current[quickSendTargetId] !== quickSendTargetToken ||
      !canQuickSendTo(contactsRef.current.find((contact) => contact.id === quickSendTargetId))) {
      setQuickSendError(t.historyRecipientUnavailable);
      return;
    }
    quickSendSendingRef.current = true;
    sendArrivalRef.current = undefined;
    setQuickSendSending(true);
    setQuickSendError(null);
    setQuickSendMenu(null);
    try {
      const next = await api.sendQuickPing({
        content: trimmed,
        target_contact_id: quickSendTargetId,
      }, revision, quickSendTargetToken);
      if (quickSendSessionRef.current !== revision) return;
      writeStoredLastTarget(quickSendTargetId);
      setQuickSendText("");
      const handoff = sendArrivalRef.current === undefined ? next.active_popup : sendArrivalRef.current;
      if (handoff && !samePopupNotification(activePayloadRef.current, handoff)) {
        closeQuickSend({ handoffToPayload: handoff });
        return;
      }
      setQuickSendSent(true);
      quickSendCloseTimerRef.current = window.setTimeout(() => {
        if (quickSendSessionRef.current === revision) closeQuickSendRef.current();
      }, QUICK_SEND_SENT_FLASH_MS);
    } catch (err) {
      if (quickSendSessionRef.current === revision) {
        setQuickSendError(err === "quick_send_recipient_unavailable" ? t.historyRecipientUnavailable : localizeError(err, t.actionFailed));
        requestAnimationFrame(() => {
          if (quickSendSessionRef.current === revision) quickSendInputRef.current?.focus();
        });
      }
    } finally {
      if (quickSendSessionRef.current === revision) {
        quickSendSendingRef.current = false;
        setQuickSendSending(false);
        // A notice this send did not hand off waits under the composer like any other.
        const arrival = sendArrivalRef.current;
        if (arrival) showReplacementRef.current(arrival);
      }
    }
  };

  // 快捷发送对象菜单打开时：点击外部关闭
  useEffect(() => {
    if (!quickSendMenu) return;
    const onDown = (e: MouseEvent) => {
      if (ignoreComposingOutsideClick()) return;
      const target = e.target as Node;
      if (
        quickSendMenuRef.current?.contains(target) ||
        quickSendTargetBtnRef.current?.contains(target)
      ) {
        return;
      }
      setQuickSendMenu(null);
    };
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, [quickSendMenu]);

  useLayoutEffect(() => {
    if (!quickSendMenu || !quickSendMenuPresence.item) return;
    const items = popupMenuItems(quickSendMenuRef.current);
    const entry = quickSendMenuEntry.current;
    const item = entry === "last" ? items[items.length - 1]
      : entry === "first" ? items[0]
      : items.find(button => button.classList.contains("is-selected")) ?? items[0];
    focusPopupMenuItem(item);
  }, [quickSendMenu, quickSendMenuPresence.item]);

  const toggleReplyDrawer = () => {
    if (!canReply || actionsDisabled) return;
    setSnoozeMenu(null);
    setActionFailed(false);
    setReplyOpen((prev) => !prev);
  };

  const actionStillApplies = (expected: PopupPayload) =>
    popupActionStillApplies(expected, activePayloadRef.current, macMotionRef.current.swap?.next);

  const handleReplySubmit = async () => {
    const trimmed = replyText.trim();
    if (
      !trimmed ||
      actionPendingRef.current ||
      replySending ||
      !replyOpenRef.current ||
      macMotionRef.current.swap?.phase === "out" ||
      !payload ||
      modeRef.current !== "expanded" ||
      quitTokenRef.current !== null ||
      activeIdRef.current !== payload.id ||
      !samePopupNotification(activePayloadRef.current, payload)
    ) {
      return;
    }
    actionPendingRef.current = true;
    setActionPending(true);
    setReplySending(true);
    setActionFailed(false);
    setSnoozeMenu(null);
    const expected = payload;
    try {
      const next = await api.replyPopup(trimmed, expected);
      setReplyOpen(false);
      setReplyText("");
      if (!next.active_popup && actionStillApplies(expected)) {
        clearPopupInput();
        activeIdRef.current = null;
        modeRef.current = "closing";
        hideCompactDuringDeparture();
        setIslandMode("closing");
      }
      if (
        !next.active_popup &&
        !isTauriRuntime() &&
        !(import.meta.env.DEV && new URLSearchParams(window.location.search).has("device-lab")) &&
        window.location.hash === "#popup"
      ) {
        window.setTimeout(() => {
          if (window.location.hash === "#popup" && activeIdRef.current === null) window.location.hash = "";
        }, 440);
      }
    } catch {
      if (actionStillApplies(expected)) {
        setActionFailed(true);
        requestAnimationFrame(() => replyInputRef.current?.focus());
      }
    } finally {
      actionPendingRef.current = false;
      setActionPending(false);
      setReplySending(false);
    }
  };

  // 菜单打开时：点击外部 / Esc 关闭；弹窗切换或收起时自动关闭
  useLayoutEffect(() => {
    if (!snoozeMenu?.initialFocus || !snoozeMenuPresence.item) return;
    const items = popupMenuItems(snoozeMenuRef.current);
    focusPopupMenuItem(snoozeMenu.initialFocus === "last" ? items[items.length - 1] : items[0]);
  }, [snoozeMenu, snoozeMenuPresence.item]);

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
      if (e.key === "Escape" && !isComposingKey(e)) {
        e.preventDefault();
        e.stopPropagation();
        setSnoozeMenu(null);
        if (snoozeMenu.initialFocus) snoozeMoreRef.current?.focus();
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
    setReplyOpen(false);
    setReplyText("");
  }, [payload?.id, payload?.occurrence_key, islandMode]);

  /** minutes：稍后；"accept"：好友请求「同意」；对象：更新提醒的下载 / 安装或 N 天后提醒；省略：知道啦 / 好友通知稍后处理 */
  const handlePopupAction = async (minutes?: number | "accept" | UpdateNoticeChoice) => {
    // A closing or swapping button may still own keyboard/a11y focus while its DOM fades.
    // Protect the command itself, rather than relying on pointer-events alone.
    if (actionPendingRef.current || macMotionRef.current.swap?.phase === "out" || !payload || modeRef.current !== "expanded" || quitTokenRef.current !== null
      || activeIdRef.current !== payload.id || !samePopupNotification(activePayloadRef.current, payload)) return;
    actionPendingRef.current = true;
    setActionPending(true);
    setActionFailed(false);
    setSnoozeMenu(null);
    setReplyOpen(false);
    const expected = payload;
    try {
      const next = typeof minutes === "object"
        ? await api.resolveUpdateNotice({ id: expected.id, occurrence_key: expected.occurrence_key ?? null }, minutes)
        : minutes === "accept"
        ? await api.acceptContactRequest(expected.id)
        : minutes === undefined
        ? await api.acknowledgePopup(expected)
        : await api.snoozePopup(minutes, expected);
      // A newer queued message may already have arrived through the event stream.
      if (!next.active_popup && actionStillApplies(expected)) {
        clearPopupInput();
        activeIdRef.current = null;
        modeRef.current = "closing";
        hideCompactDuringDeparture();
        setIslandMode("closing");
      }
      if (!next.active_popup && !isTauriRuntime() && !(import.meta.env.DEV && new URLSearchParams(window.location.search).has("device-lab")) && window.location.hash === "#popup") {
        window.setTimeout(() => {
          if (window.location.hash === "#popup" && activeIdRef.current === null) window.location.hash = "";
        }, 440);
      }
    } catch {
      // Keep the unread notification visible when the write/command failed.
      if (actionStillApplies(expected)) setActionFailed(true);
    } finally {
      actionPendingRef.current = false;
      setActionPending(false);
    }
  };

  const closing = islandMode === "closing";
  const actionsDisabled = actionPending || macSwappingOut || islandMode !== "expanded" || quitToken !== null;
  const relativeTimeLabel = payload
    ? formatPopupRelativeTime(payload.created_at_ms, nowTick)
    : "";
  // Self reminders and previews come from this user; the stored nickname is no longer edited.
  const senderName = !payload ? "" : updateNotice ? t.appName
    : payload.origin_contact_id === "self" ? t.relations.self_user : payload.sender_name;
  const updateHeading = updateNotice ? (updateAvailable ? t.popupUpdate.availableHeader : t.popupUpdate.readyHeader) : null;
  const compactLabel = updateHeading ? t.popupUpdate.expandAria(updateHeading) : t.popupCompactAria(senderName);
  const senderLabel = !payload
    ? ""
    : actionFailed
    ? t.actionFailed
    : friendNotice
    ? t.friends.popupHeader
    : (updateHeading ?? localizePopupHeader(
        payload.header_label,
        senderName,
        payload.is_snooze_followup,
        payload.source_kind === "scheduled_reminder",
        payload.reply_to_message
      ));
  const selectedQuickSendContact = recipientTokensRef.current[quickSendTargetId] === quickSendTargetToken
    ? contacts.find((c) => c.id === quickSendTargetId)
    : undefined;
  const quickSendContactName = selectedQuickSendContact
    ? selectedQuickSendContact.is_self
      ? t.relations.self_user
      : selectedQuickSendContact.name
    : quickSendTargetId ? t.historyRecipientUnavailable : t.relations.self_user;
  const quickSendTargetDnd = Boolean(
    selectedQuickSendContact &&
      (selectedQuickSendContact.remote_dnd_enabled ||
        (selectedQuickSendContact.is_self && selfDndEnabled))
  );
  const quickSendTargetUnpaired = Boolean(
    selectedQuickSendContact &&
      !selectedQuickSendContact.is_self &&
      !isContactPaired(selectedQuickSendContact)
  );
  const hasVisibleSurface = Boolean(payload || quickSendMounted);
  const skipWarmup = hasVisibleSurface || quitToken !== null || reduceMotion;
  useEffect(() => {
    if (!warming) return;
    if (skipWarmup) { finishWarmup(); return; }
    const timeout = window.setTimeout(finishWarmup, 2300);
    return () => window.clearTimeout(timeout);
  }, [warming, skipWarmup, finishWarmup]);

  return (
    <div
      ref={stageRef}
      className="dp-island-stage"
      data-mode={islandMode}
      data-shape={layout.shape}
      data-camera-aware={layout.camera_width > 0}
      data-motion-policy={mac ? "mac" : "legacy"}
      data-hover-state={popupHoverState(interaction)}
      data-hover-preview={popupHoverState(interaction) === "preview"}
      data-expanded-by={interaction.source ?? "none"}
      data-reply-open={replyOpen ? "true" : "false"}
      data-quick-send-open={quickSendOpen ? "true" : "false"}
      data-notification-id={quickSendOpen ? "__quick_send__" : (payload?.id ?? "")}
      onPointerDownCapture={event => {
        if (modeRef.current === "expanded" && event.target instanceof Element
          && event.target.closest(".dp-island-inner,.dp-island-menu")) applyInteraction({ type: "click" });
      }}
      aria-hidden={closing || !hasVisibleSurface}
      style={{ width: STAGE_W, height: stageHeight, "--island-content-inset": `${layout.top_inset}px`,
        ...(layout.shape === "capsule" && layout.camera_width > 0 && wingMetrics
          ? { "--island-shell-top": `${capsuleIslandGeometry(layout, wingMetrics).top}px` } : {}) } as React.CSSProperties}
    >
      {warming && !skipWarmup && wingMetrics && layout.shape === "plain" &&
        <PopupWarmup width={STAGE_W} height={stageHeight} metrics={macContentMetricsRef.current}
          frames={macPopupFrames(layout, compactSize, null, wingMetrics, STAGE_W,
            EXPANDED_SHORT.w, EXPANDED_SHORT.h, 0, EXPANDED_SHORT.r)}
          finish={finishWarmup} />}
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
        height={stageHeight}
        viewBox={`0 0 ${STAGE_W} ${stageHeight}`}
        aria-hidden="true"
      >
        <defs>
          {!mac && <>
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
          </>}
          <clipPath id="dpIslandLiveClip">
            <path ref={clipPathRef} d="" />
          </clipPath>
        </defs>

        <g ref={mainShellRef}>
        <path ref={fillPathRef} data-popup-shell d="" fill={mac ? "var(--island-camera-fill)" : "url(#dpIslandFill)"}
          fillOpacity={mac ? 1 : undefined} />
        <path
          ref={rimPathRef}
          d=""
          fill="none"
          stroke={mac ? "none" : "url(#dpIslandRim)"}
          strokeWidth="1.2"
          clipPath="url(#dpIslandLiveClip)"
        />
        </g>
        <g ref={cameraShellRef}>
          <path ref={cameraPathRef} data-camera-shell d="" fill="var(--island-camera-fill)" />
        </g>
      </svg>

      {/* Inner content clipped cleanly to the exact live SVG G3 clipPath */}
      <div
        className="dp-island-content-mask"
        data-popup-hover-surface
        onClick={event => {
          if (modeRef.current !== "compact") return;
          const rect = stageRef.current?.getBoundingClientRect();
          if (rect) handlePopupClick({ x: event.clientX - rect.x, y: event.clientY - rect.y, inside_window: true });
        }}
        onPointerEnter={() => { if (!nativeHoverAuthorityRef.current || !isMacPopup(layoutRef.current)) applyInteraction({ type: "enter" }); }}
        onPointerLeave={() => { if (!nativeHoverAuthorityRef.current || !isMacPopup(layoutRef.current)) applyInteraction({ type: "leave" }); }}
        style={{
          width: STAGE_W,
          height: stageHeight,
          clipPath: "url(#dpIslandLiveClip)",
          pointerEvents: closing || !hasVisibleSurface ? "none" : "auto",
        }}
      >
        {quickSendMounted ? (
          (mac ? macExpandedMounted : (islandMode === "expanded" || (islandMode === "closing" && hasExpandedRef.current))) && (
          <div
            ref={macContentRef}
            className="dp-island-inner dp-island-inner-quicksend"
            style={{
              width: EXPANDED_SHORT.w,
              height: expandedHeight,
              left: CENTER_X - EXPANDED_SHORT.w / 2,
              top: mac && layout.camera_width > 0 ? cameraContentTop(layout)
                : "calc(var(--island-shell-top) + var(--island-content-inset))",
              pointerEvents: islandMode === "expanded" && quickSendOpen ? "auto" : "none",
              opacity: mac ? 0 : undefined,
            }}
          >
            <PopupHomeGroup mac={mac} groupRef={macHomeRef}>
              <div ref={quickSendRef} className="dp-island-quick-send">
                <div ref={headerLayerRef} className="dp-island-qs-header">
                  <div className="dp-island-qs-left">
                    <button
                      ref={quickSendTargetBtnRef}
                      type="button"
                      className={`dp-island-qs-target${quickSendMenu ? " open" : ""}`}
                      aria-haspopup="menu"
                      aria-expanded={Boolean(quickSendMenu)}
                      aria-label={t.popupQuickSendTargetAria}
                      disabled={quickSendSending || quickSendSent || !quickSendOpen}
                      onClick={event => { if (event.detail <= 1) toggleQuickSendMenu(); }}
                      onKeyDown={event => {
                        if (quickSendMenu || (event.key !== "ArrowDown" && event.key !== "ArrowUp")) return;
                        event.preventDefault();
                        toggleQuickSendMenu(event.key === "ArrowDown" ? "first" : "last");
                      }}
                    >
                      <span className="dp-island-qs-avatar">
                        <CharacterAvatar
                          avatarId={selectedQuickSendContact?.avatar_id ?? "girl_warm"}
                          customAvatarUrl={selectedQuickSendContact?.custom_avatar_url ?? null}
                          size={22}
                          seamless
                        />
                      </span>
                      <span className="dp-island-qs-to">{t.popupQuickSendTo}</span>
                      <span className="dp-island-qs-name" title={quickSendContactName}>
                        {quickSendContactName}
                      </span>
                      {quickSendTargetDnd && (
                        <IconMoon size={12} className="dp-island-qs-dnd" />
                      )}
                      <IconChevronDown
                        size={13}
                        className={`dp-chevron ${quickSendMenu ? "rotated" : ""}`}
                      />
                    </button>
                    {quickSendTargetUnpaired && (
                      <span className="dp-island-qs-badge">{t.popupQuickSendUnpaired}</span>
                    )}
                  </div>
                  <div className="dp-island-qs-right">
                    {quickSendError && (
                      <span className="dp-island-qs-error" role="alert" title={quickSendError}>
                        {quickSendError}
                      </span>
                    )}
                    <button
                      type="button"
                      className="dp-island-qs-close"
                      aria-label={t.popupQuickSendCloseAria}
                      disabled={quickSendSending}
                      onClick={event => { if (event.detail <= 1) closeQuickSend(); }}
                    >
                      <IconClose size={13} />
                    </button>
                  </div>
                </div>

                <div ref={quickRowLayerRef} className="dp-island-qs-row">
                  <input
                    ref={quickSendInputRef}
                    type="text"
                    className="dp-island-reply-input dp-island-qs-input"
                    value={quickSendText}
                    disabled={quickSendSending || quickSendSent || !quickSendOpen}
                    placeholder={t.popupQuickSendPlaceholder(quickSendContactName)}
                    maxLength={500}
                    onCompositionStart={onCompositionStart}
                    onCompositionEnd={event => finishComposition(event.currentTarget)}
                    onBlur={event => finishComposition(event.currentTarget)}
                    onChange={e => {
                      setQuickSendText(e.target.value);
                      if (quickSendError) setQuickSendError(null);
                    }}
                    onKeyDown={e => {
                      if (isComposerImeKey(e.nativeEvent)) return;
                      if (e.key === "Enter") {
                        e.preventDefault();
                        void handleQuickSendSubmit();
                      } else if (e.key === "Escape") {
                        e.preventDefault();
                        e.stopPropagation();
                        if (quickSendMenu) setQuickSendMenu(null);
                        else closeQuickSend();
                      }
                    }}
                  />
                  <button
                    type="button"
                    className={`dp-island-reply-send dp-island-qs-send${quickSendSent ? " is-sent" : ""}`}
                    disabled={quickSendSending || quickSendSent || !quickSendOpen || !quickSendText.trim() || !canQuickSendTo(selectedQuickSendContact)}
                    onClick={event => { if (event.detail <= 1) void handleQuickSendSubmit(); }}
                  >
                    {quickSendSent ? <IconCheck size={14} /> : <IconSend size={13} />}
                    <span>{quickSendSent ? t.sentDone : t.popupReplySend}</span>
                  </button>
                </div>
              </div>
            </PopupHomeGroup>
          </div>
          )
        ) : payload && (
          <>
            {/* Compact Dynamic Island pill */}
            {cameraWings ? (
            <div ref={compactRef} className="dp-island-camera-compact" aria-hidden={islandMode !== "compact"}
              style={mac ? { opacity: 0 } : undefined}>
              {(["left", "right"] as const).map(side => {
                const wing = cameraWings[side];
                return <button key={side} ref={side === "left" ? leftWingRef : rightWingRef} type="button" data-camera-wing={side}
                  className="dp-island-camera-wing"
                  tabIndex={islandMode === "compact" ? 0 : -1}
                  aria-label={compactLabel}
                  onClick={handleExpandFromCompact}
                  style={{ left: wing.x, top: wing.y, width: wing.width, height: wing.height,
                    pointerEvents: islandMode === "compact" ? "auto" : "none" }}>
                  {side === "left" ? <>
                    <span className={updateNotice ? "dp-island-camera-avatar is-app-logo" : "dp-island-camera-avatar"}>
                      {updateNotice ? <img className="dp-island-app-logo" src={appIconSmallUrl} alt="" draggable={false} />
                        : <CharacterAvatar avatarId={payload.avatar_id} customAvatarUrl={payload.custom_avatar_url} size={24}
                          animated={mac} active={islandMode === "compact"} seamless />}
                    </span>
                    <span ref={senderLabelRef} className="dp-island-compact-name">{senderName}</span>
                  </> : <span className="dp-island-compact-right">
                    <span className="dp-island-compact-dot" aria-hidden="true" />
                    <span ref={noticeLabelRef}>{queuedRemaining > 0 ? t.popupCompactNewMsgs(queuedRemaining + 1)
                      : friendNotice ? t.friends.popupCompact
                      : updateNotice ? (updateAvailable ? t.popupUpdate.compactAvailable : t.popupUpdate.compactReady)
                      : t.popupCompactNewMsg}</span>
                  </span>}
                </button>;
              })}
            </div>
            ) : (
            <div
              ref={compactRef}
              className="dp-island-compact"
              role="button"
              tabIndex={islandMode === "compact" ? 0 : -1}
              aria-label={compactLabel}
              aria-hidden={islandMode !== "compact"}
              onClick={handleExpandFromCompact}
              onKeyDown={(e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  handleExpandFromCompact();
                }
              }}
              style={{
                opacity: mac ? 0 : undefined,
                width: compactSize.w,
                height: compactSize.h,
                left: CENTER_X - compactSize.w / 2,
                top: layout.camera_width > 0 ? compactFallbackTop(layout, floatingTopRef.current)
                  : "calc(var(--island-shell-top) + var(--island-content-inset))",
                pointerEvents: islandMode === "compact" ? "auto" : "none",
              }}
            >
              <div className="dp-island-compact-left">
                <div className={updateNotice ? "dp-island-compact-avatar is-app-logo" : "dp-island-compact-avatar"}>
                  {updateNotice ? <img className="dp-island-app-logo" src={appIconSmallUrl} alt="" draggable={false} />
                    : <CharacterAvatar avatarId={payload.avatar_id} customAvatarUrl={payload.custom_avatar_url} size={layout.shape === "plain" || layout.shape === "capsule" ? 24 : 30} animated={mac} active={islandMode === "compact"} seamless />}
                </div>
                <span ref={senderLabelRef} className="dp-island-compact-name">
                  {senderName}
                </span>
              </div>
              <div className="dp-island-compact-right">
                <span className="dp-island-compact-dot" aria-hidden="true" />
                <span ref={noticeLabelRef}>
                  {queuedRemaining > 0
                    ? t.popupCompactNewMsgs(queuedRemaining + 1)
                    : friendNotice
                    ? t.friends.popupCompact
                    : updateNotice
                    ? (updateAvailable ? t.popupUpdate.compactAvailable : t.popupUpdate.compactReady)
                    : t.popupCompactNewMsg}
                </span>
              </div>
            </div>
            )}

            {/* Full expanded Dynamic Island card */}
            {(mac ? macExpandedMounted : (islandMode === "expanded" || (islandMode === "closing" && hasExpandedRef.current))) && (
            <div
              ref={macContentRef}
              className="dp-island-inner"
              style={{
                width: EXPANDED_SHORT.w,
                height: expandedHeight,
                left: CENTER_X - EXPANDED_SHORT.w / 2,
                top: mac && layout.camera_width > 0 ? cameraContentTop(layout)
                  : "calc(var(--island-shell-top) + var(--island-content-inset))",
                pointerEvents: islandMode === "expanded" ? "auto" : "none",
                opacity: mac ? 0 : undefined,
              }}
            >
              <PopupHomeGroup mac={mac} groupRef={macHomeRef}>
              <div className="dp-island-main-row">
              {/* 图片人物持续待机；SVG 角色在消息展开时播放收到消息。 */}
              <div ref={avatarRef} className="dp-island-avatar">
                {updateNotice ? <img className="dp-island-app-logo is-figure" src={appIconUrl} alt="" draggable={false} />
                  : <div className="dp-island-figure">
                  <AvatarFigure avatarId={payload?.avatar_id} customAvatarUrl={payload?.custom_avatar_url} activity="received" active={islandMode === "expanded"} playbackKey={payload?.id} />
                </div>}
              </div>

              <div ref={bodyRef} className="dp-island-body">
                <div ref={textRef} className="dp-island-text-group">
                  <div
                    key={`tx-${swapKey}`}
                    className={!mac && swapKey > 0 ? "dp-island-swap-in" : undefined}
                  >
                    <div ref={headerLayerRef} className="dp-island-header-row">
                      <span className="dp-island-header-sender" title={senderLabel}>
                        {senderLabel}
                      </span>
                      <span className="dp-island-header-meta">
                        {queuedRemaining > 0 && (
                          <span key={`q-${payload.id}-${queuedRemaining}`} className="dp-island-queue-badge">
                            {t.popupQueueRemaining(queuedRemaining)}
                          </span>
                        )}
                        <span className="dp-island-header-time">
                          {relativeTimeLabel}
                        </span>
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
                      disabled={actionsDisabled}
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
                      disabled={actionsDisabled}
                      onClick={event => { if (event.detail <= 1) void handlePopupAction(updateNotice ? { remindDays: 1 } : 10); }}
                    >
                      <IconClock size={14} />
                      <span>{updateNotice ? t.popupUpdate.remind(1) : t.popupSnooze}</span>
                    </button>
                    <span className="dp-island-split-divider" aria-hidden="true" />
                    <button
                      ref={snoozeMoreRef}
                      type="button"
                      className={`dp-island-btn snooze-more ${snoozeMenu ? "open" : ""}`}
                      aria-haspopup="menu"
                      aria-expanded={Boolean(snoozeMenu)}
                      aria-label={updateNotice ? t.popupUpdate.remindMoreAria : t.popupSnoozeMoreAria}
                      title={updateNotice ? t.popupUpdate.remindMoreAria : t.popupSnoozeMoreAria}
                      disabled={actionsDisabled}
                      onClick={event => { if (event.detail <= 1) toggleSnoozeMenu(event.detail === 0 ? "first" : undefined); }}
                      onKeyDown={event => {
                        if (snoozeMenu || (event.key !== "ArrowDown" && event.key !== "ArrowUp")) return;
                        event.preventDefault();
                        toggleSnoozeMenu(event.key === "ArrowDown" ? "first" : "last");
                      }}
                    >
                      <IconChevronDown
                        size={14}
                        className={`dp-chevron ${snoozeMenu ? "rotated" : ""}`}
                      />
                    </button>
                  </div>
                  )}
                  {canReply && (
                    <button
                      type="button"
                      className={`dp-island-btn reply${replyOpen ? " open" : ""}`}
                      aria-expanded={replyOpen}
                      disabled={actionsDisabled}
                      onClick={event => { if (event.detail <= 1) toggleReplyDrawer(); }}
                    >
                      <IconReply size={14} />
                      <span>{t.popupReply}</span>
                    </button>
                  )}

                  <button
                    type="button"
                    className="dp-island-btn ack"
                    disabled={actionsDisabled}
                    onClick={event => { if (event.detail <= 1) void handlePopupAction(friendRequest ? "accept" : updateNotice ? { accept: true } : undefined); }}
                  >
                    {updateAvailable ? <IconDownload size={14} /> : updateNotice ? <IconArrowClockwise size={14} /> : <IconCheck size={14} />}
                    <span>{updateNotice ? (updateAvailable ? t.popupUpdate.download : t.popupUpdate.install)
                      : friendRequest ? t.friends.accept : t.popupAck}</span>
                  </button>
                </div>
              </div>
              </div>

              {replyPresence.item && (
                <div
                  ref={replyDrawerRef}
                  className={`dp-island-reply-drawer${replyPresence.closing ? " is-closing" : ""}`}
                >
                  <div className="dp-island-reply-row">
                    <input
                      ref={replyInputRef}
                      type="text"
                      className="dp-island-reply-input"
                      value={replyText}
                      disabled={actionsDisabled || replySending || !replyDrawerActive}
                      placeholder={t.popupReplyPlaceholder}
                      maxLength={500}
                      onCompositionStart={onCompositionStart}
                      onCompositionEnd={event => finishComposition(event.currentTarget)}
                      onBlur={event => finishComposition(event.currentTarget)}
                      onChange={e => {
                        setReplyText(e.target.value);
                        if (actionFailed) setActionFailed(false);
                      }}
                      onKeyDown={e => {
                        if (isComposerImeKey(e.nativeEvent)) return;
                        if (e.key === "Enter") {
                          e.preventDefault();
                          void handleReplySubmit();
                        } else if (e.key === "Escape") {
                          e.preventDefault();
                          e.stopPropagation();
                          setReplyOpen(false);
                        }
                      }}
                    />
                    <button
                      type="button"
                      className="dp-island-reply-send"
                      disabled={actionsDisabled || replySending || !replyDrawerActive || !replyText.trim()}
                      onClick={event => { if (event.detail <= 1) void handleReplySubmit(); }}
                    >
                      <IconSend size={13} />
                      <span>{t.popupReplySend}</span>
                    </button>
                  </div>
                </div>
              )}
              </PopupHomeGroup>
            </div>
            )}
          </>
        )}
      </div>

      {/* 快捷发送对象菜单：渲染在裁切层之外，不受灵动岛轮廓裁切 */}
      {quickSendMenuPresence.item && (
        <div
          ref={quickSendMenuRef}
          className={`dp-island-menu dp-island-qs-menu${
            quickSendMenuPresence.item.flipUp ? " flip-up" : ""
          }${quickSendMenuPresence.closing ? " is-closing" : ""}`}
          role="menu"
          aria-label={t.popupQuickSendTargetAria}
          onKeyDown={event => {
            if (event.key === "Tab") {
              setQuickSendMenu(null);
              quickSendTargetBtnRef.current?.focus();
            } else movePopupMenuFocus(event);
          }}
          style={{
            top: quickSendMenuPresence.item.top,
            left: quickSendMenuPresence.item.left,
          }}
          onScroll={() => {
            if (!mac || !quickSendMenu || !quickSendMenuRef.current || !inputMenuRef.current) return;
            const menu = quickSendMenuRef.current;
            const origin = inputMenuRef.current;
            menuRowsRef.current = [...menu.querySelectorAll<HTMLButtonElement>('button[role="menuitem"]')].map(element => ({
              element,
              rect: {
                left: origin.left + element.offsetLeft,
                top: origin.top + element.offsetTop - menu.scrollTop,
                width: element.offsetWidth,
                height: element.offsetHeight,
              },
            }));
            refreshMenuHover();
          }}
        >
          {(selectableQuickSendContacts.length > 0 ? selectableQuickSendContacts : contacts).map((contact) => {
            const label = contact.is_self ? t.relations.self_user : contact.name;
            const selected = contact.id === selectedQuickSendContact?.id;
            const dnd = contact.remote_dnd_enabled || (contact.is_self && selfDndEnabled);
            return (
              <button
                key={contact.id}
                type="button"
                role="menuitem"
                tabIndex={-1}
                aria-current={selected || undefined}
                className={`dp-island-qs-option${selected ? " is-selected" : ""}`}
                disabled={quickSendMenuPresence.closing || quickSendSending}
                onClick={event => { if (event.detail <= 1) handleSelectQuickSendTarget(contact.id); }}
              >
                <span className="dp-island-qs-option-avatar">
                  <CharacterAvatar
                    avatarId={contact.avatar_id}
                    customAvatarUrl={contact.custom_avatar_url ?? null}
                    size={20}
                    seamless
                  />
                </span>
                <span className="dp-island-qs-option-name">{label}</span>
                {dnd && <IconMoon size={11} className="dp-island-qs-dnd" />}
                {!contact.is_self && <span className="dp-island-qs-option-rel">{t.relations[contact.relation]}</span>}
                {selected && <IconCheck size={13} className="dp-island-qs-option-check" />}
              </button>
            );
          })}
        </div>
      )}

      {/* 稍后时长菜单：渲染在裁切层之外，避免被灵动岛轮廓截断 */}
      {snoozeMenuPresence.item && (
        <div
          ref={snoozeMenuRef}
          className={`dp-island-menu${
            snoozeMenuPresence.item.flipUp ? " flip-up" : ""
          }${snoozeMenuPresence.closing ? " is-closing" : ""}`}
          role="menu"
          aria-label={updateNotice ? t.popupUpdate.remindMoreAria : t.popupSnoozeMoreAria}
          onKeyDown={event => {
            if (event.key === "Tab") {
              setSnoozeMenu(null);
              if (snoozeMenu?.initialFocus) snoozeMoreRef.current?.focus();
            } else movePopupMenuFocus(event);
          }}
          style={{
            top: snoozeMenuPresence.item.top,
            right: snoozeMenuPresence.item.right,
          }}
        >
          {updateNotice ? UPDATE_REMIND_DAYS.map((days) => (
            <button
              key={`days-${days}`}
              type="button"
              role="menuitem"
              tabIndex={-1}
              disabled={snoozeMenuPresence.closing || actionsDisabled}
              onClick={event => { if (event.detail <= 1) void handlePopupAction({ remindDays: days }); }}
            >
              {t.popupUpdate.remind(days)}
            </button>
          )) : SNOOZE_OPTIONS.map((minutes) => (
            <button
              key={minutes}
              type="button"
              role="menuitem"
              tabIndex={-1}
              disabled={snoozeMenuPresence.closing || actionsDisabled}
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
