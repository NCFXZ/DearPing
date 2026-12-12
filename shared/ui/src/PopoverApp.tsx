import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "./api";
import { CharacterAvatar } from "./components/Avatars";
import { AvatarEditor } from "./components/AvatarEditor";
import { ConfirmSheet } from "./components/ConfirmSheet";
import { ContactEditor } from "./components/ContactEditor";
import { CreateView } from "./components/CreateView";
import { PeopleView, type PeopleTab } from "./components/PeopleView";
import { RemindersView, type ActivityTab } from "./components/RemindersView";
import { SettingsModal } from "./components/SettingsModal";
import { MyDevicesView } from "./components/MyDevicesView";
import {
  IconChevronLeft,
  IconList,
  IconPlus,
  IconSettings,
} from "./components/Icons";
import { OVERLAY_ROOT_ID } from "./components/OverlayPortal";
import { I18nProvider, resolveLanguage, useI18n } from "./i18n";
import type {
  AppStateSnapshot,
  BannerToast,
  PatchReminderInput,
  ScheduleRule,
} from "./types";
import { applyThemeMode, isNativeWindowFrame } from "./utils/appearance";
import { useScrollFades } from "./utils/useScrollFades";
import { buildG3RoundedRectPath } from "./utils/g3Squircle";
import { subscribeWithInitial } from "./utils/subscribeWithInitial";
import { historyReplyAction, historyResendAction, type ReplyDraft, type ResendDraft } from "./utils/historyActions";
import { isContactPaired } from "./utils/contactState";
import { reminderState } from "./utils/reminderState";
import { isComposingKey } from "./utils/keyboard";

/**
 * 导航：唯一根页「发送」；二级页「提醒与记录」「我们」「设置」；
 * 三级页只用于编辑（对象 / 形象 / 提醒 / 加密通道），返回与 Esc 统一由顶栏逐级处理。
 */
type Route =
  | { name: "send" }
  | { name: "activity" }
  | { name: "people" }
  | { name: "settings" }
  | { name: "contact"; contactId: string | null }
  | { name: "avatar" }
  | { name: "reminder"; reminderId: string }
  | { name: "sync" }
  | { name: "devices" }
  | { name: "shortcuts" };

type NavDir = "none" | "push" | "pop";

const ROOT: Route = { name: "send" };

/** 这些页面保持主小窗常驻（复制口令、切换窗口时不自动隐藏） */
const PINNED_ROUTES: Route["name"][] = [
  "people",
  "contact",
  "avatar",
  "settings",
  "sync",
  "devices",
  "shortcuts",
];

const TOAST_MS = 4800;
const INITIAL_STATE_RETRY_MS = 500;

const CARD_W = 366;
const CARD_H = 482;
const CARD_R = 22;

export const PopoverApp: React.FC = () => {
  const [state, setState] = useState<AppStateSnapshot | null>(null);
  const mounted = useRef(false);
  const observedRevision = useRef(0);
  const refreshRequest = useRef(0);
  const acceptSnapshot = useCallback((next: AppStateSnapshot) => {
    observedRevision.current++;
    setState(next);
  }, []);

  useEffect(() => {
    mounted.current = true;
    const stop = subscribeWithInitial(
      [api.onStateChanged], api.getAppState, acceptSnapshot, undefined, INITIAL_STATE_RETRY_MS,
    );
    return () => {
      mounted.current = false;
      refreshRequest.current++;
      stop();
    };
  }, [acceptSnapshot]);

  // Commands can return a state captured before a newer broadcast. Re-read the
  // committed state and discard that read if another observation wins the race.
  const refreshState = useCallback(() => {
    const request = ++refreshRequest.current;
    const revision = observedRevision.current;
    void api.getAppState().then(next => {
      if (mounted.current && request === refreshRequest.current && revision === observedRevision.current) {
        acceptSnapshot(next);
      }
    }).catch(() => {});
  }, [acceptSnapshot]);

  const resolvedLang = resolveLanguage(state?.preferences?.language);

  useEffect(() => {
    document.documentElement.lang = resolvedLang;
    document.documentElement.dataset.lang = resolvedLang;
  }, [resolvedLang]);

  return (
    <I18nProvider language={resolvedLang}>
      <PopoverContent state={state} onStateUpdated={refreshState} />
    </I18nProvider>
  );
};

const PopoverContent: React.FC<{
  state: AppStateSnapshot | null;
  onStateUpdated: (next: AppStateSnapshot) => void;
}> = ({ state, onStateUpdated }) => {
  const { t, localizeNextTrigger } = useI18n();
  const cardRef = useRef<HTMLDivElement>(null);
  useScrollFades(cardRef);
  const [popoverVisible, setPopoverVisible] = useState(true);
  const [stack, setStack] = useState<Route[]>([ROOT]);
  const [composer, setComposer] = useState<{ revision: number; draft?: ResendDraft; reply?: ReplyDraft }>({ revision: 0 });
  const [navDir, setNavDir] = useState<NavDir>("none");
  const [activityTab, setActivityTab] = useState<ActivityTab>("reminders");
  const [peopleTab, setPeopleTab] = useState<PeopleTab>("contacts");
  const [toast, setToast] = useState<BannerToast | null>(null);
  // 当前页是否有未保存修改；离开前用 pendingNav 暂存导航动作并弹出二次确认
  const [dirty, setDirty] = useState(false);
  const [pendingNav, setPendingNav] = useState<(() => void) | null>(null);

  const route = stack[stack.length - 1];
  const currentRouteRef = useRef(route);
  currentRouteRef.current = route;
  const isRoot = stack.length === 1;
  const activeReminderCount = state
    ? state.reminders.filter((r) => reminderState(r) === "active").length
    : 0;
  const prevReminderCountRef = useRef<number | null>(null);
  const [badgePopKey, setBadgePopKey] = useState(0);
  const [badgePopping, setBadgePopping] = useState(false);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    void api
      .onPopoverVisibility((visible: boolean) => {
        if (!active) return;
        setPopoverVisible(visible);
      })
      .then((fn: () => void) => {
        if (active) {
          unlisten = fn;
        } else {
          fn();
        }
      })
      .catch(() => undefined);
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    if (!state) return;
    if (prevReminderCountRef.current === null) {
      prevReminderCountRef.current = activeReminderCount;
      return;
    }
    if (prevReminderCountRef.current !== activeReminderCount) {
      prevReminderCountRef.current = activeReminderCount;
      if (isRoot && activeReminderCount > 0) {
        setBadgePopKey((k) => k + 1);
        setBadgePopping(true);
      }
    }
  }, [state, activeReminderCount, isRoot]);

  useEffect(() => {
    if (!isRoot) setBadgePopping(false);
  }, [isRoot]);

  useEffect(() => {
    document.title = t.appTitle;
  }, [t.appTitle]);

  // Apply persisted theme preference (system / light / dark)
  useEffect(() => {
    if (state?.preferences) {
      applyThemeMode(state.preferences.theme_mode);
    }
  }, [state?.preferences?.theme_mode]);

  useEffect(() => {
    void api.setPopoverPinned(PINNED_ROUTES.includes(route.name));
  }, [route.name]);

  // 成功提示条短暂停留后自动收起
  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(null), TOAST_MS);
    return () => window.clearTimeout(timer);
  }, [toast]);

  /** 有未保存修改时先确认，再执行导航 */
  const guard = useCallback(
    (action: () => void) => {
      if (dirty) {
        setPendingNav(() => action);
      } else {
        action();
      }
    },
    [dirty]
  );

  // A native menu request uses the same unsaved-edit confirmation as the
  // toolbar. Keep the listener mounted while the current guard changes.
  const openSettingsRef = useRef<() => void>(() => {});
  openSettingsRef.current = () => guard(() => {
    setDirty(false);
    setToast(null);
    setNavDir("push");
    setStack([ROOT, { name: "settings" }]);
  });
  const handledSettingsRequest = useRef(0);
  useEffect(() => subscribeWithInitial(
    [api.onOpenSettings], api.getPendingSettingsRequest,
    revision => {
      if (!Number.isSafeInteger(revision) || revision <= handledSettingsRequest.current) return;
      handledSettingsRequest.current = revision;
      openSettingsRef.current();
      void api.acknowledgeSettingsRequest(revision).catch(() => undefined);
    },
  ), []);

  /** 从根页重新进入某条路径（顶栏入口） */
  const openFromRoot = (routes: Route[]) =>
    guard(() => {
      setDirty(false);
      setToast(null);
      setNavDir("push");
      setStack([ROOT, ...routes]);
    });

  const push = (next: Route) =>
    guard(() => {
      setDirty(false);
      setToast(null);
      setNavDir("push");
      setStack((s) => [...s, next]);
    });

  /** 立即返回上一级（已确认或无修改） */
  const popNow = useCallback(() => {
    setDirty(false);
    setNavDir("pop");
    setStack((s) => (s.length > 1 ? s.slice(0, -1) : s));
  }, []);

  const goBack = useCallback(() => guard(popNow), [guard, popNow]);

  // Escape 逐级返回；根页隐藏小窗（浮层、菜单等会先 preventDefault 自行处理）
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.key !== "Escape" || isComposingKey(e)) return;
      if (pendingNav) return;
      if (stack.length > 1) {
        goBack();
      } else {
        void api.hidePopover();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [stack.length, goBack, pendingNav]);

  // 正在编辑的提醒 / 对象被删除（例如另一端解除配对）时自动返回
  useEffect(() => {
    if (
      state &&
      ((route.name === "reminder" && !state.reminders.some((r) => r.id === route.reminderId)) ||
        (route.name === "contact" && route.contactId !== null && !state.contacts.some(c => c.id === route.contactId)))
    ) {
      setDirty(false);
      setNavDir("pop");
      setStack(s => s[s.length - 1] === route ? s.slice(0, -1) : s);
    }
  }, [state, route, popNow]);

  const cardG3Path = useMemo(
    () => buildG3RoundedRectPath(CARD_W, CARD_H, CARD_R, 0, 0, 0.6),
    []
  );

  // 系统原生窗口框（Windows Acrylic 等）：圆角/描边/阴影由系统绘制，卡片铺满窗口
  const nativeFrame = isNativeWindowFrame();
  const wrapStyle = nativeFrame ? undefined : { width: CARD_W, height: CARD_H };
  const cardStyle = nativeFrame
    ? undefined
    : { clipPath: `path('${cardG3Path}')` };

  if (!state) {
    return (
      <div className="dp-popover-shell">
        <div className="dp-popover-shadow-wrap" style={wrapStyle}>
          <div ref={cardRef} className="dp-popover-card dp-loading" style={cardStyle}>
            {t.loadingApp}
          </div>
        </div>
      </div>
    );
  }

  const unpairedTarget = (next: AppStateSnapshot, targetContactId: string) => {
    const target = next.contacts.find((c) => c.id === targetContactId);
    const isRemote = Boolean(target && !target.is_self);
    const isPaired = isContactPaired(target);
    return { target, isRemote, unpaired: isRemote && !isPaired };
  };

  const handleCreateReminder = async (
    title: string,
    targetContactId: string,
    schedule: ScheduleRule,
    expectedRecipient?: string,
  ): Promise<BannerToast> => {
    const next = await api.createReminder({
      title,
      target_contact_id: targetContactId,
      schedule,
    }, expectedRecipient);
    onStateUpdated(next);
    setActivityTab("reminders");

    const created = next.reminders[0];
    const { target, isRemote, unpaired } = unpairedTarget(next, targetContactId);
    if (unpaired && target) {
      return {
        title: t.toastSavedUnpairedTitle,
        subtitle: t.toastSavedUnpairedSub(target.name),
        actionLabel: t.toastGoPair,
        actionContactId: target.id,
      };
    }
    const nextLabel = localizeNextTrigger(created?.next_trigger_label);
    return {
      title: isRemote ? t.toastSavedRemoteTitle : t.toastSavedLocalTitle,
      subtitle: created
        ? t.toastSavedSub(created.target_name, nextLabel)
        : t.toastSavedDone,
    };
  };

  const handleSendInstant = async (
    content: string,
    targetContactId: string,
    reply?: ReplyDraft,
    expectedRecipient?: string,
  ): Promise<BannerToast> => {
    const next = await api.sendInstantPing({
      content,
      target_contact_id: targetContactId,
      reply_to_id: reply?.replyToId ?? null,
      reply_to_message: reply?.replyToMessage ?? null,
    }, expectedRecipient);
    onStateUpdated(next);

    const { target, isRemote, unpaired } = unpairedTarget(next, targetContactId);
    if (unpaired && target) {
      return {
        title: t.toastPingUnpairedTitle,
        subtitle: t.toastPingUnpairedSub(target.name),
        actionLabel: t.toastGoPair,
        actionContactId: target.id,
      };
    }
    return {
      title: isRemote ? t.toastPingRemoteTitle : t.toastPingLocalTitle,
      subtitle: t.toastPingSub(target?.name ?? "", content),
    };
  };

  const handleResendPing = (historyId: string) => {
    const item = state.history.find(entry => entry.id === historyId);
    const action = item ? historyResendAction(item, state.instant_pings, state.contacts) : null;
    if (!action?.visible || !("draft" in action)) {
      setToast({ title: action?.visible && "reason" in action && action.reason === "recipientUnavailable" ? t.historyRecipientUnavailable : t.historyMessageMissing });
      return;
    }
    // Prepare a fresh send; history actions never send without confirmation.
    setDirty(false); setToast(null); setNavDir("pop"); setStack([ROOT]);
    setComposer(prev => ({ revision: prev.revision + 1, draft: action.draft }));
  };

  const handleReplyHistory = (historyId: string) => {
    const item = state.history.find(entry => entry.id === historyId);
    const action = item ? historyReplyAction(item, state.instant_pings, state.reminders, state.contacts) : null;
    if (!action?.visible || !("draft" in action)) {
      setToast({ title: action?.visible && "reason" in action && action.reason === "recipientUnavailable" ? t.historyRecipientUnavailable : t.historyReplyMessageMissing });
      return;
    }
    setDirty(false); setToast(null); setNavDir("pop"); setStack([ROOT]);
    setComposer(prev => ({ revision: prev.revision + 1, reply: action.draft }));
  };

  const handleUpdateReminder = async (
    input: PatchReminderInput,
    isCurrentDraft: () => boolean,
    expectedRecipient?: string,
  ) => {
    const next = await api.patchReminder(input, expectedRecipient);
    onStateUpdated(next);
    if (currentRouteRef.current !== route || !isCurrentDraft()) return;
    popNow();
    setActivityTab("reminders");
    const updated = next.reminders.find((r) => r.id === input.id);
    const nextLabel = localizeNextTrigger(updated?.next_trigger_label);
    setToast({
      title: t.toastReminderUpdated,
      subtitle: updated ? t.toastSavedSub(updated.target_name, nextLabel) : undefined,
    });
  };

  const handleToggleReminder = async (id: string, enabled: boolean) => {
    onStateUpdated(await api.toggleReminder(id, enabled));
  };

  const handleDeleteReminder = async (id: string) => {
    onStateUpdated(await api.deleteReminder(id));
  };

  const handleDeleteHistory = async (id: string) => {
    onStateUpdated(await api.deleteHistory(id));
  };

  /** 三级编辑页保存后：返回上一级并在其顶部给出结果 */
  const handleEditorSaved = (next: AppStateSnapshot, message: string) => {
    // A completed save belongs to the editor that started it. A later page can
    // have newer state and a different unsaved draft; state events still deliver
    // the persisted result independently of this editor callback.
    if (currentRouteRef.current !== route) return;
    onStateUpdated(next);
    setDirty(false);
    setNavDir("pop");
    // A sync event may already have returned from this deleted editor.
    setStack(s => s[s.length - 1] === route ? s.slice(0, -1) : s);
    setToast({ title: message });
  };

  const openContact = (contactId: string | null) =>
    push({ name: "contact", contactId });

  const syncDotClass =
    state.sync_status.state === "connected"
      ? "online"
      : state.sync_status.state === "connecting"
      ? "connecting"
      : state.sync_status.state === "error"
      ? "error"
      : "idle";

  const syncTitle =
    state.sync_status.state === "connected"
      ? t.syncConnectedTooltip(state.sync_status.paired_rooms)
      : state.sync_status.state === "connecting"
      ? t.syncConnectingTooltip
      : state.sync_status.state === "error"
      ? t.syncErrorTooltip
      : t.syncLocalTooltip;

  const remoteContacts = state.contacts.filter((c) => !c.is_self);
  // 等待对方同意的对象还不算「对方」，顶栏优先显示已建立的伴侣 / 亲友
  const confirmedContacts = remoteContacts.filter((c) => !c.pending_request);
  const peer =
    confirmedContacts.find((c) => c.relation === "partner") ?? confirmedContacts[0];
  const requestCount = state.contact_requests.length;
  const editingReminder =
    route.name === "reminder"
      ? state.reminders.find((r) => r.id === route.reminderId) ?? null
      : null;
  const editingContact =
    route.name === "contact" && route.contactId
      ? state.contacts.find((c) => c.id === route.contactId) ?? null
      : null;

  const title =
    route.name === "activity"
      ? t.navActivity
      : route.name === "people"
      ? t.navPeople
      : route.name === "settings"
      ? t.settings
      : route.name === "contact"
      ? route.contactId
        ? t.titleEditContact
        : t.titleAddContact
      : route.name === "avatar"
      ? t.titleEditAvatar
      : route.name === "reminder"
      ? t.titleEditReminder
      : route.name === "devices"
      ? t.myDevices.title
      : route.name === "shortcuts"
      ? t.shortcuts.title
      : route.name === "sync"
      ? t.encryptedChannel
      : "";

  const routeKey =
    route.name === "contact"
      ? `contact:${route.contactId ?? "new"}`
      : route.name === "reminder"
      ? `reminder:${route.reminderId}`
      : route.name;

  const stageClass = `dp-route-stage${navDir === "push" ? " is-push" : navDir === "pop" ? " is-pop" : ""}`;
  const pairLabel = [
    t.navPairAria(peer?.name),
    syncTitle,
    requestCount > 0 ? t.friends.badgeAria(requestCount) : "",
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <div className="dp-popover-shell">
      <div className="dp-popover-shadow-wrap" style={wrapStyle}>
        <div ref={cardRef} className="dp-popover-card" style={cardStyle}>
          {/* Unified single-row topbar: [左：我们/返回] [中：页面标题] [右：提醒 + 设置] */}
          <header className="dp-topbar" data-tauri-drag-region>
              <div className="dp-topbar-side dp-topbar-left" data-tauri-drag-region>
                  <button
                    type="button"
                    className="dp-topbar-pair-btn"
                    hidden={!isRoot}
                    onClick={() => {
                      setPeopleTab("contacts");
                      openFromRoot([{ name: "people" }]);
                    }}
                    title={pairLabel}
                    aria-label={pairLabel}
                  >
                    <span className="dp-pair-avatar">
                      <CharacterAvatar avatarId={state.profile.avatar_id} customAvatarUrl={state.profile.custom_avatar_url} size={24} />
                    </span>
                    {peer ? (
                      <span className="dp-pair-avatar is-peer">
                        <CharacterAvatar
                          avatarId={peer.avatar_id}
                          customAvatarUrl={peer.custom_avatar_url}
                          size={24}
                        />
                      </span>
                    ) : (
                      <span className="dp-pair-avatar is-peer is-empty">
                        <IconPlus size={12} />
                      </span>
                    )}
                    <span
                      className={`dp-brand-dot ${syncDotClass}`}
                      aria-hidden="true"
                    />
                    {requestCount > 0 && (
                      <span className="dp-request-dot dp-icon-pop" aria-hidden="true" />
                    )}
                  </button>
                  <button
                    type="button"
                    className="dp-topbar-back-btn dp-topbar-fade"
                    hidden={isRoot}
                    onClick={goBack}
                  >
                    <IconChevronLeft size={16} />
                    <span>{t.back}</span>
                  </button>
              </div>

              <span
                key={title}
                className={`dp-topbar-title${
                  title && navDir === "push"
                    ? " is-push"
                    : title && navDir === "pop"
                    ? " is-pop"
                    : ""
                }`}
                data-tauri-drag-region
              >
                {title}
              </span>

              <div className="dp-topbar-side dp-topbar-right" data-tauri-drag-region>
                {isRoot && (
                  <div className="dp-topbar-right-group dp-topbar-fade">
                    <button
                      type="button"
                      className="dp-topbar-btn"
                      onClick={() => {
                        setActivityTab("reminders");
                        openFromRoot([{ name: "activity" }]);
                      }}
                      aria-label={t.navRemindersAria(activeReminderCount)}
                      title={t.navRemindersAria(activeReminderCount)}
                    >
                      <IconList size={14} />
                      <span>{t.navRemindersBtn}</span>
                      {activeReminderCount > 0 && (
                        <span
                          key={badgePopKey}
                          className={`dp-count-badge${badgePopping ? " dp-icon-pop" : ""}`}
                          onAnimationEnd={() => setBadgePopping(false)}
                        >
                          {activeReminderCount}
                        </span>
                      )}
                    </button>
                    <button
                      type="button"
                      className="dp-topbar-icon-btn"
                      onClick={() => openFromRoot([{ name: "settings" }])}
                      title={t.settings}
                      aria-label={t.settings}
                    >
                      <IconSettings size={16} />
                    </button>
                  </div>
                )}
              </div>
            </header>

            {/* Main body */}
            <main className="dp-main-content">
              <div hidden={!isRoot} className={isRoot ? stageClass : undefined}>
                <CreateView
                  key={composer.revision}
                  active={isRoot}
                  draft={composer.draft}
                  reply={composer.reply}
                  contacts={state.contacts}
                  recipientTokens={state.recipient_tokens}
                  instantPings={state.instant_pings}
                  dndEnabled={state.preferences.dnd_enabled}
                  timezoneLabel={state.timezone_label}
                  onCreateReminder={handleCreateReminder}
                  onSendInstant={handleSendInstant}
                  onOpenContact={(id) => openContact(id)}
                  onOpenPeople={() => {
                    setPeopleTab("contacts");
                    openFromRoot([{ name: "people" }]);
                  }}
                />
              </div>
              {!isRoot && <div key={routeKey} className={stageClass}>
                {route.name === "reminder" && editingReminder && (
                  <CreateView
                    key={editingReminder.id}
                    editing={editingReminder}
                    contacts={state.contacts}
                    recipientTokens={state.recipient_tokens}
                    instantPings={state.instant_pings}
                    dndEnabled={state.preferences.dnd_enabled}
                    timezoneLabel={state.timezone_label}
                    onCreateReminder={handleCreateReminder}
                    onSendInstant={handleSendInstant}
                    onUpdateReminder={handleUpdateReminder}
                    onOpenContact={(id) => openContact(id)}
                    onOpenPeople={() => undefined}
                    onDirtyChange={setDirty}
                  />
                )}

                {route.name === "activity" && (
                  <RemindersView
                    reminders={state.reminders}
                    history={state.history}
                    instantPings={state.instant_pings}
                    contacts={state.contacts}
                    activeTab={activityTab}
                    onTabChange={setActivityTab}
                    toast={toast}
                    onDismissToast={() => setToast(null)}
                    onToggleReminder={handleToggleReminder}
                    onDeleteReminder={handleDeleteReminder}
                    onEditReminder={(id) => push({ name: "reminder", reminderId: id })}
                    onResendPing={handleResendPing}
                    onReplyHistory={handleReplyHistory}
                    onDeleteHistory={handleDeleteHistory}
                  />
                )}

                {route.name === "people" && (
                  <PeopleView
                    state={state}
                    tab={peopleTab}
                    onTabChange={(tab) => guard(() => {
                      setDirty(false);
                      setToast(null);
                      setPeopleTab(tab);
                    })}
                    toast={toast}
                    onToast={setToast}
                    onOpenContact={openContact}
                    onOpenAvatarEditor={() => push({ name: "avatar" })}
                    onStateUpdated={onStateUpdated}
                    onDirtyChange={setDirty}
                    active={popoverVisible}
                  />
                )}

                {route.name === "contact" && (
                  <ContactEditor
                    key={route.contactId ?? "new"}
                    contact={editingContact}
                    onSaved={handleEditorSaved}
                    onRemoved={handleEditorSaved}
                    onDirtyChange={setDirty}
                  />
                )}

                {route.name === "avatar" && (
                  <AvatarEditor
                    state={state}
                    onSaved={handleEditorSaved}
                    onCancel={popNow}
                    onDirtyChange={setDirty}
                    active={popoverVisible}
                  />
                )}

                {route.name === "devices" && <MyDevicesView state={state} onStateUpdated={onStateUpdated} />}

                {(route.name === "settings" || route.name === "sync" || route.name === "shortcuts") && (
                  <SettingsModal
                    key={route.name}
                    state={state}
                    page={
                      route.name === "sync"
                        ? "sync"
                        : route.name === "shortcuts"
                        ? "shortcuts"
                        : "general"
                    }
                    active={popoverVisible}
                    onOpenSync={() => push({ name: "sync" })}
                    onOpenDevices={() => push({ name: "devices" })}
                    onOpenShortcuts={() => push({ name: "shortcuts" })}
                    onStateUpdated={onStateUpdated}
                    onDirtyChange={setDirty}
                  />
                )}
              </div>}
            </main>

          {/* 浮层挂载点：时间/日期选择器、二次确认经 OverlayPortal 渲染于此，覆盖整张卡片 */}
          <div id={OVERLAY_ROOT_ID} className="dp-overlay-root" />

          <ConfirmSheet
            open={Boolean(pendingNav)}
            title={t.discardTitle}
            desc={t.discardDesc}
            cancelLabel={t.keepEditing}
            confirmLabel={t.discardConfirm}
            onCancel={() => setPendingNav(null)}
            onConfirm={() => {
              const action = pendingNav;
              setPendingNav(null);
              setDirty(false);
              action?.();
            }}
          />
        </div>

        {/* Crisp hairline rim following the exact G3 contour (custom frame only) */}
        {!nativeFrame && (
          <svg
            className="dp-popover-g3-border"
            width={CARD_W}
            height={CARD_H}
            viewBox={`0 0 ${CARD_W} ${CARD_H}`}
            aria-hidden="true"
          >
            <path d={cardG3Path} fill="none" strokeWidth="1" />
          </svg>
        )}
      </div>
    </div>
  );
};
