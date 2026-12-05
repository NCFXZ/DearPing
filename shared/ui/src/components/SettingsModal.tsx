import React, { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import { LANGUAGE_OPTIONS, useI18n } from "../i18n";
import type {
  AppPreferences,
  AppStateSnapshot,
  SyncSettings,
  ThemeMode,
} from "../types";
import { Collapse } from "./Collapse";
import { IconChevronDown, IconChevronRight, IconMoon } from "./Icons";
import { SelectDropdown } from "./SelectDropdown";
import { UpdateActionButton } from "./UpdateActionButton";
import { usePresence } from "../utils/motion";
import { createCoalescingToggleQueue, createPreferenceQueue } from "../utils/preferenceQueue";
import {
  captureShortcutEvent,
  DEFAULT_QUICK_SEND_SHORTCUT,
  formatModifierParts,
  formatShortcutCompact,
  formatShortcutParts,
  isMacPlatform,
} from "../utils/shortcut";

/** 「设置」二级页（通用）与其三级页「加密通道」「快捷键」 */
export type SettingsPage = "general" | "sync" | "shortcuts";

interface SettingsModalProps {
  state: AppStateSnapshot;
  page: SettingsPage;
  active?: boolean;
  onOpenSync: () => void;
  onOpenDevices: () => void;
  onOpenShortcuts: () => void;
  onStateUpdated: (next: AppStateSnapshot) => void;
  /** 加密通道表单是否有未保存修改（由顶栏返回 / Esc 做二次确认） */
  onDirtyChange?: (dirty: boolean) => void;
}

const DEFAULT_SYNC: SyncSettings = {
  enabled: true,
  broker_host: "broker.emqx.io",
  broker_port: 8883,
  use_tls: true,
  username: null,
  password: null,
};

// A route remount must queue its first recording change after the previous cleanup.
let shortcutCommands = Promise.resolve();
function enqueueShortcutCommand<T>(run: () => Promise<T>): Promise<T> {
  const command = shortcutCommands.then(run);
  shortcutCommands = command.then(() => {}, () => {});
  return command;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  state,
  page,
  active = true,
  onOpenSync,
  onOpenDevices,
  onOpenShortcuts,
  onStateUpdated,
  onDirtyChange,
}) => {
  const { lang, t, localizeError } = useI18n();
  const autostartUnsupported = document.documentElement.dataset.autostartSupported === "unsupported";
  const screenShareSuppressionUnsupported = document.documentElement.dataset.screenShareSuppression === "unsupported";
  const globalShortcutUnsupported = document.documentElement.dataset.globalShortcutSupported === "unsupported";
  const macPlatform = isMacPlatform();
  const preferenceQueue = useMemo(() => createPreferenceQueue(state.preferences, api.patchPreferences), []);
  useLayoutEffect(() => { preferenceQueue.observe(state.preferences); }, [state.preferences, preferenceQueue]);
  const [optimisticPrefs, setOptimisticPrefs] = useState<Partial<AppPreferences>>({});
  const optimisticTokensRef = useRef<Partial<Record<keyof AppPreferences, number>>>({});
  const nextOptimisticTokenRef = useRef(0);
  const [optimisticAutostart, setOptimisticAutostart] = useState<boolean | null>(null);
  const prefs: AppPreferences = { ...state.preferences, ...optimisticPrefs };
  const autostartEnabled = optimisticAutostart ?? state.autostart_enabled;
  const autostartMountedRef = useRef(true);
  useEffect(() => {
    autostartMountedRef.current = true;
    return () => { autostartMountedRef.current = false; };
  }, []);

  const themeOptions = useMemo<{ value: ThemeMode; label: string }[]>(
    () => [
      { value: "system", label: t.themes.system },
      { value: "light", label: t.themes.light },
      { value: "dark", label: t.themes.dark },
    ],
    [t]
  );

  // Sync settings form
  const [syncForm, setSyncForm] = useState<SyncSettings>(state.sync_settings);
  const [portInput, setPortInput] = useState<string>(
    String(state.sync_settings.broker_port)
  );
  const [showAuthFields, setShowAuthFields] = useState(
    Boolean(state.sync_settings.username || state.sync_settings.password)
  );
  const [syncBaseline, setSyncBaseline] = useState(state.sync_settings);
  const [syncLoaded, setSyncLoaded] = useState(false);
  const [savingSync, setSavingSync] = useState(false);
  const syncWritePending = useRef(false);
  const syncEditRevision = useRef(0);
  const editedSyncFields = useRef(new Set<keyof SyncSettings>());
  const authToggled = useRef(false);
  const [feedback, setFeedback] = useState<string | null>(null);
  const feedbackTimerRef = useRef<number | undefined>(undefined);
  const mountedRef = useRef(false);
  useEffect(() => {
    mountedRef.current = true;
  }, []);
  const feedbackToast = usePresence(feedback);
  const authFields = usePresence(showAuthFields);

  const editSyncField = <K extends keyof SyncSettings>(key: K, value: SyncSettings[K]) => {
    syncEditRevision.current++;
    editedSyncFields.current.add(key);
    setSyncForm(current => ({ ...current, [key]: value }));
  };

  // Shortcuts 3rd-level page recorder state
  const [recordingShortcut, setRecordingShortcut] = useState(false);
  const [heldModifiers, setHeldModifiers] = useState<string[]>([]);
  const [shortcutSaving, setShortcutSaving] = useState(false);
  const [shortcutError, setShortcutError] = useState<string | null>(null);
  const [shortcutRegistrationError, setShortcutRegistrationError] = useState<string | null>(null);
  const shortcutPillRef = useRef<HTMLButtonElement>(null);
  const shortcutPageActive = page === "shortcuts" && active && !globalShortcutUnsupported;

  const currentShortcut = prefs.quick_send_shortcut ?? DEFAULT_QUICK_SEND_SHORTCUT;
  const { windowsSpaceLabel } = t.shortcuts;
  const shortcutParts = useMemo(
    () => formatShortcutParts(currentShortcut, macPlatform, windowsSpaceLabel),
    [currentShortcut, macPlatform, windowsSpaceLabel]
  );
  const shortcutCompact = useMemo(
    () => formatShortcutCompact(currentShortcut, macPlatform, windowsSpaceLabel),
    [currentShortcut, macPlatform, windowsSpaceLabel]
  );
  const defaultShortcutCompact = useMemo(
    () => formatShortcutCompact(DEFAULT_QUICK_SEND_SHORTCUT, macPlatform, windowsSpaceLabel),
    [macPlatform, windowsSpaceLabel]
  );
  const displayedShortcutParts = recordingShortcut
    ? (heldModifiers.length > 0 ? [...heldModifiers, "…"] : [])
    : shortcutParts;

  const commitShortcutRef = useRef<(nextCanonical: string) => Promise<void>>(async () => {});
  commitShortcutRef.current = async (nextCanonical: string) => {
    setShortcutSaving(true);
    setShortcutError(null);
    try {
      const next = await enqueueShortcutCommand(() => preferenceQueue.save({ quick_send_shortcut: nextCanonical }));
      if (!autostartMountedRef.current) return;
      onStateUpdated(next);
      showFeedback(nextCanonical ? t.shortcuts.saved : t.shortcuts.cleared);
    } catch (err) {
      if (!autostartMountedRef.current) return;
      setShortcutError(localizeError(err, t.feedbackPrefsFailed));
    } finally {
      if (autostartMountedRef.current) setShortcutSaving(false);
    }
  };

  useEffect(() => {
    if (!shortcutPageActive) {
      setRecordingShortcut(false);
      setHeldModifiers([]);
      setShortcutError(null);
      setShortcutRegistrationError(null);
    }
  }, [shortcutPageActive]);

  useEffect(() => {
    if (!shortcutPageActive) return;
    return () => { void enqueueShortcutCommand(() => api.setShortcutRecording(false)).catch(() => {}); };
  }, [shortcutPageActive]);

  useEffect(() => {
    if (!shortcutPageActive || shortcutSaving) return;
    let current = true;
    void enqueueShortcutCommand(() => api.setShortcutRecording(recordingShortcut)).then(
      () => { if (current) setShortcutRegistrationError(null); },
      (err) => { if (current) setShortcutRegistrationError(localizeError(err, t.feedbackPrefsFailed)); }
    );
    return () => { current = false; };
  }, [shortcutPageActive, shortcutSaving, recordingShortcut, localizeError, t.feedbackPrefsFailed]);

  useEffect(() => {
    if (!shortcutPageActive || !recordingShortcut) return;

    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const result = captureShortcutEvent(e, macPlatform);
      if (result.kind === "cancel") {
        setRecordingShortcut(false);
        setHeldModifiers([]);
        setShortcutError(null);
        return;
      }
      if (result.kind === "clear") {
        setRecordingShortcut(false);
        setHeldModifiers([]);
        void commitShortcutRef.current("");
        return;
      }
      if (result.kind === "modifier-only") {
        setHeldModifiers(result.parts);
        setShortcutError(null);
        return;
      }
      if (result.kind === "invalid") {
        setShortcutError(macPlatform ? t.shortcuts.needModifier : t.shortcuts.needWindowsModifier);
        return;
      }
      if (result.kind === "unsupported-keypad") {
        setShortcutError(t.shortcuts.keypadUnsupported);
        return;
      }
      setRecordingShortcut(false);
      setHeldModifiers([]);
      void commitShortcutRef.current(result.canonical);
    };

    const onKeyUp = (e: KeyboardEvent) => {
      setHeldModifiers(
        formatModifierParts(
          { control: e.ctrlKey, alt: e.altKey, shift: e.shiftKey, meta: e.metaKey },
          macPlatform
        )
      );
    };

    const onMouseDown = (e: MouseEvent) => {
      if (shortcutPillRef.current?.contains(e.target as Node)) return;
      setRecordingShortcut(false);
      setHeldModifiers([]);
      setShortcutError(null);
    };

    const onBlur = () => {
      setRecordingShortcut(false);
      setHeldModifiers([]);
    };

    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("keyup", onKeyUp, true);
    document.addEventListener("mousedown", onMouseDown, true);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("keyup", onKeyUp, true);
      document.removeEventListener("mousedown", onMouseDown, true);
      window.removeEventListener("blur", onBlur);
    };
  }, [shortcutPageActive, recordingShortcut, macPlatform, t.shortcuts]);

  const showFeedback = (msg: string) => {
    window.clearTimeout(feedbackTimerRef.current);
    setFeedback(msg);
    feedbackTimerRef.current = window.setTimeout(() => setFeedback(null), 2200);
  };

  useEffect(() => () => window.clearTimeout(feedbackTimerRef.current), []);

  const parsedPort = /^\d+$/.test(portInput) ? Number(portInput) : NaN;
  const portValid =
    Number.isInteger(parsedPort) && parsedPort >= 1 && parsedPort <= 65535;
  const syncDirty =
    page === "sync" &&
    (!portValid ||
      JSON.stringify({ ...syncForm, broker_port: parsedPort }) !==
        JSON.stringify(syncBaseline));
  useEffect(() => {
    onDirtyChange?.(syncDirty);
  }, [syncDirty, onDirtyChange]);

  const syncLoadFeedback = useRef({ showFeedback, localizeError, fallback: t.feedbackSaveFailed });
  syncLoadFeedback.current = { showFeedback, localizeError, fallback: t.feedbackSaveFailed };
  useEffect(() => {
    if (page !== "sync") return;
    let current = true;
    // Broadcasts have no transport credentials. Read them from the main-only API.
    void api.getSyncSettings().then(
      loaded => {
        if (!current) return;
        const edited = editedSyncFields.current;
        setSyncBaseline(loaded);
        setSyncForm(draft => {
          const retainedFields = Array.from(edited, key => [key, draft[key]]);
          return { ...loaded, ...Object.fromEntries(retainedFields) };
        });
        if (!edited.has("broker_port")) setPortInput(String(loaded.broker_port));
        if (!authToggled.current) setShowAuthFields(Boolean(loaded.username || loaded.password));
        setSyncLoaded(true);
      },
      err => {
        if (!current) return;
        const { showFeedback, localizeError, fallback } = syncLoadFeedback.current;
        showFeedback(localizeError(err, fallback));
      },
    );
    return () => { current = false; };
  }, [page]);

  const handleSaveSync = async () => {
    if (syncWritePending.current || !syncLoaded) return;
    if (!portValid) {
      showFeedback(t.feedbackSaveFailed);
      return;
    }
    syncWritePending.current = true;
    setSavingSync(true);
    const startedAt = syncEditRevision.current;
    try {
      const cleaned: SyncSettings = {
        ...syncForm,
        broker_host: syncForm.broker_host.trim(),
        broker_port: parsedPort,
        username: syncForm.username?.trim() || null,
        password: syncForm.password || null,
      };
      const next = await api.updateSyncSettings(cleaned);
      onStateUpdated(next);
      setSyncBaseline(next.sync_settings);
      if (syncEditRevision.current === startedAt) {
        setSyncForm(next.sync_settings);
        setPortInput(String(next.sync_settings.broker_port));
      }
      showFeedback(t.feedbackSyncSaved);
    } catch (err) {
      showFeedback(localizeError(err, t.feedbackSaveFailed));
    } finally {
      syncWritePending.current = false;
      setSavingSync(false);
    }
  };

  const handleResetDefaultSync = () => {
    syncEditRevision.current++;
    editedSyncFields.current = new Set(Object.keys(DEFAULT_SYNC) as (keyof SyncSettings)[]);
    authToggled.current = true;
    setSyncForm(DEFAULT_SYNC);
    setPortInput(String(DEFAULT_SYNC.broker_port));
    setShowAuthFields(false);
  };

  const autostartHooksRef = useRef({
    onStateUpdated,
    showFeedback,
    localizeError,
    autostartFailedMsg: t.feedbackAutostartFailed,
  });
  autostartHooksRef.current = {
    onStateUpdated,
    showFeedback,
    localizeError,
    autostartFailedMsg: t.feedbackAutostartFailed,
  };

  const autostartQueue = useMemo(
    () =>
      createCoalescingToggleQueue(api.setAutostartEnabled, {
        onSuccess(next, _applied, hasPending) {
          if (!autostartMountedRef.current) return;
          if (!hasPending) {
            autostartHooksRef.current.onStateUpdated(next);
            setOptimisticAutostart(null);
          }
        },
        onError(err, hasPending) {
          if (!autostartMountedRef.current) return;
          if (!hasPending) {
            autostartHooksRef.current.showFeedback(
              autostartHooksRef.current.localizeError(err, autostartHooksRef.current.autostartFailedMsg)
            );
            setOptimisticAutostart(null);
          }
        },
      }),
    []
  );

  const handleToggleAutostart = () => {
    if (autostartUnsupported) return;
    const nextValue = !autostartEnabled;
    setOptimisticAutostart(nextValue);
    autostartQueue.toggle(nextValue);
  };

  const handleUpdatePreferences = async (patch: Partial<AppPreferences>) => {
    const token = ++nextOptimisticTokenRef.current;
    const keys = Object.keys(patch) as (keyof AppPreferences)[];
    for (const k of keys) optimisticTokensRef.current[k] = token;
    setOptimisticPrefs((prev) => ({ ...prev, ...patch }));
    try {
      const next = await preferenceQueue.save(patch);
      onStateUpdated(next);
    } catch (err) {
      showFeedback(localizeError(err, t.feedbackPrefsFailed));
    } finally {
      setOptimisticPrefs((prev) => {
        let changed = false;
        const copy = { ...prev };
        for (const k of keys) {
          if (optimisticTokensRef.current[k] === token && k in copy) {
            delete copy[k];
            changed = true;
          }
        }
        return changed ? copy : prev;
      });
    }
  };

  const handleCheckUpdates = async () => {
    try {
      const next = await api.checkForUpdates();
      onStateUpdated(next);
    } catch (err) {
      showFeedback(localizeError(err, t.updateFailedLabel));
    }
  };

  const handleDownloadUpdate = async () => {
    try {
      const next = await api.downloadUpdate();
      onStateUpdated(next);
    } catch (err) {
      showFeedback(localizeError(err, t.updateFailedLabel));
    }
  };

  const handleInstallUpdate = async () => {
    try {
      await api.installUpdate();
    } catch (err) {
      showFeedback(localizeError(err, t.updateFailedLabel));
    }
  };

  const syncStatusLabel =
    state.sync_status.state === "connected"
      ? t.syncLong.connected(state.sync_status.paired_rooms)
      : t.syncLong[state.sync_status.state];

  const upd = state.update_status;
  const portLabel = lang === "zh-CN" ? "端口" : lang === "zh-TW" ? "連接埠" : "Port";

  return (
    <div className="dp-settings-view">
      {feedbackToast.item && (
        <Collapse closing={feedbackToast.closing}>
          <div className="dp-settings-toast" role="status" aria-live="polite">
            {feedbackToast.item}
          </div>
        </Collapse>
      )}

      <div className="dp-settings-body">
        {page === "general" && (
          <div className="dp-settings-section dp-settings-general">
            <div className="dp-settings-group">
              <div className="dp-settings-group-title">
                {t.groupAppearanceGeneral}
              </div>
              <div className="dp-settings-utility-card">
                <button type="button" className="dp-utility-row" onClick={onOpenDevices}>
                  <span>{t.myDevices.title}</span>
                  <IconChevronRight size={14} className="dp-utility-arrow" />
                </button>
                <div className="dp-utility-divider" />
                <button type="button" className="dp-utility-row" onClick={onOpenShortcuts}>
                  <span>{t.shortcuts.title}</span>
                  <span className="dp-utility-trailing">
                    <IconChevronRight size={14} className="dp-utility-arrow" />
                  </span>
                </button>
                <div className="dp-utility-divider" />
                <div className="dp-setting-row-static">
                  <span className="dp-switch-label">{t.themeLabel}</span>
                  <SelectDropdown
                    size="sm"
                    align="right"
                    ariaLabel={t.themeLabel}
                    value={prefs.theme_mode}
                    onChange={(mode) =>
                      void handleUpdatePreferences({ theme_mode: mode })
                    }
                    options={themeOptions}
                  />
                </div>
                <div className="dp-utility-divider" />
                <div className="dp-setting-row-static">
                  <span className="dp-switch-label">{t.languageLabel}</span>
                  <SelectDropdown
                    size="sm"
                    align="right"
                    ariaLabel={t.languageLabel}
                    value={lang}
                    onChange={(nextLang) =>
                      void handleUpdatePreferences({ language: nextLang })
                    }
                    options={LANGUAGE_OPTIONS}
                  />
                </div>
                <div className="dp-utility-divider" />
                <div
                  className={`dp-switch-row-inline${
                    autostartUnsupported ? " is-disabled" : ""
                  }`}
                  onClick={
                    autostartUnsupported
                      ? undefined
                      : () => void handleToggleAutostart()
                  }
                >
                  <span className="dp-switch-label">{t.autostartLabel}</span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={autostartEnabled}
                    aria-label={t.autostartLabel}
                    disabled={autostartUnsupported}
                    className={`dp-ios-switch ${
                      autostartEnabled ? "on" : ""
                    }`}
                    onClick={(e) => {
                      e.stopPropagation();
                      void handleToggleAutostart();
                    }}
                  >
                    <span className="dp-ios-switch-thumb" />
                  </button>
                </div>
                {autostartUnsupported && (
                  <div className="dp-setting-row-static dp-setting-row-note">
                    <span className="dp-helper-text" role="note">{t.autostartUnavailable}</span>
                  </div>
                )}
              </div>
            </div>

            <div className="dp-settings-group">
              <div className="dp-settings-group-title">
                {t.groupNotifications}
              </div>
              <div className="dp-settings-utility-card">
                <div
                  className="dp-switch-row-inline"
                  onClick={() =>
                    void handleUpdatePreferences({
                      dnd_enabled: !prefs.dnd_enabled,
                    })
                  }
                >
                  <span className="dp-switch-label">
                    <span>{t.dndLabel}</span>
                    {prefs.dnd_enabled && (
                      <IconMoon size={12} className="dp-dnd-moon dp-icon-pop" />
                    )}
                  </span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={prefs.dnd_enabled}
                    aria-label={t.dndLabel}
                    className={`dp-ios-switch ${
                      prefs.dnd_enabled ? "on" : ""
                    }`}
                    onClick={(e) => {
                      e.stopPropagation();
                      void handleUpdatePreferences({
                        dnd_enabled: !prefs.dnd_enabled,
                      });
                    }}
                  >
                    <span className="dp-ios-switch-thumb" />
                  </button>
                </div>

                <div className="dp-utility-divider" />

                <div
                  className="dp-switch-row-inline"
                  onClick={() =>
                    void handleUpdatePreferences({
                      auto_expand_popup: !prefs.auto_expand_popup,
                    })
                  }
                >
                  <span className="dp-switch-label">{t.autoExpandLabel}</span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={prefs.auto_expand_popup}
                    aria-label={t.autoExpandLabel}
                    className={`dp-ios-switch ${
                      prefs.auto_expand_popup ? "on" : ""
                    }`}
                    onClick={(e) => {
                      e.stopPropagation();
                      void handleUpdatePreferences({
                        auto_expand_popup: !prefs.auto_expand_popup,
                      });
                    }}
                  >
                    <span className="dp-ios-switch-thumb" />
                  </button>
                </div>

                <div className="dp-utility-divider" />

                {screenShareSuppressionUnsupported ? (
                  <div className="dp-setting-row-static dp-setting-row-note">
                    <span className="dp-helper-text" role="note">{t.captureProtectionUnavailable}</span>
                  </div>
                ) : (
                  <div
                    className="dp-switch-row-inline"
                    onClick={() =>
                      void handleUpdatePreferences({
                        hide_popup_when_screen_sharing:
                          !prefs.hide_popup_when_screen_sharing,
                      })
                    }
                  >
                    <span className="dp-switch-label">{t.hideOnShareLabel}</span>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={prefs.hide_popup_when_screen_sharing}
                      aria-label={t.hideOnShareLabel}
                      className={`dp-ios-switch ${
                        prefs.hide_popup_when_screen_sharing ? "on" : ""
                      }`}
                      onClick={(e) => {
                        e.stopPropagation();
                        void handleUpdatePreferences({
                          hide_popup_when_screen_sharing:
                            !prefs.hide_popup_when_screen_sharing,
                        });
                      }}
                    >
                      <span className="dp-ios-switch-thumb" />
                    </button>
                  </div>
                )}
                <div className="dp-setting-row-static dp-setting-row-note dp-capture-protection-note">
                  <span className="dp-helper-text" role="note">{t.captureProtectionLimited}</span>
                </div>
              </div>
            </div>

            <div className="dp-settings-group">
              <div className="dp-settings-group-title">{t.groupSyncAbout}</div>
              <div className="dp-settings-utility-card">
                <button
                  type="button"
                  className="dp-utility-row"
                  onClick={onOpenSync}
                >
                  <span>{t.encryptedChannel}</span>
                  <span className="dp-utility-trailing">
                    <span
                      className={`dp-utility-status state-${state.sync_status.state}`}
                    >
                      <span className="dp-status-dot" />
                      {t.syncShort[state.sync_status.state]}
                    </span>
                    <IconChevronRight size={14} className="dp-utility-arrow" />
                  </span>
                </button>

                <div className="dp-utility-divider" />

                <div className="dp-setting-row-static">
                  <span className="dp-version-info">
                    <span>{t.versionLabel}</span>
                    <span className="dp-version-badge">
                      v{state.app_version}
                    </span>
                  </span>
                  <UpdateActionButton
                    status={upd}
                    onCheck={() => void handleCheckUpdates()}
                    onDownload={() =>
                      upd.asset_download_url
                        ? void handleDownloadUpdate()
                        : void handleInstallUpdate()
                    }
                    onInstall={() => void handleInstallUpdate()}
                  />
                </div>

                <div className="dp-utility-divider" />

                <div
                  className="dp-switch-row-inline"
                  onClick={() =>
                    void handleUpdatePreferences({
                      auto_download_updates: !prefs.auto_download_updates,
                    })
                  }
                >
                  <span className="dp-switch-label">
                    {t.autoDownloadUpdatesLabel}
                  </span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={prefs.auto_download_updates}
                    aria-label={t.autoDownloadUpdatesLabel}
                    className={`dp-ios-switch ${
                      prefs.auto_download_updates ? "on" : ""
                    }`}
                    onClick={(e) => {
                      e.stopPropagation();
                      void handleUpdatePreferences({
                        auto_download_updates: !prefs.auto_download_updates,
                      });
                    }}
                  >
                    <span className="dp-ios-switch-thumb" />
                  </button>
                </div>

                <div className="dp-utility-divider" />

                <button
                  type="button"
                  className="dp-utility-row danger"
                  onClick={() => void api.quitApp()}
                >
                  <span>{t.quitApp}</span>
                </button>
              </div>
            </div>
          </div>
        )}

        {page === "shortcuts" && (
          <div className="dp-settings-section">
            <div className="dp-settings-utility-card">
              <div className={`dp-setting-row-static${macPlatform ? "" : " dp-shortcut-row"}`}>
                <span className="dp-switch-label">{t.shortcuts.quickSendLabel}</span>
                <button
                  ref={shortcutPillRef}
                  type="button"
                  className={`dp-shortcut-pill${recordingShortcut ? " is-recording" : ""}${
                    !recordingShortcut && shortcutParts.length === 0 ? " is-empty" : ""
                  }`}
                  aria-label={t.shortcuts.recordAria(shortcutCompact)}
                  aria-pressed={recordingShortcut}
                  disabled={shortcutSaving || globalShortcutUnsupported}
                  onClick={() => {
                    if (shortcutSaving || globalShortcutUnsupported) return;
                    setShortcutError(null);
                    setHeldModifiers([]);
                    setRecordingShortcut((prev) => !prev);
                  }}
                >
                  {displayedShortcutParts.length > 0 ? (
                    macPlatform ? (
                      displayedShortcutParts.map((part, idx) => (
                        <span key={`${part}-${idx}`} className="dp-shortcut-key">
                          {part}
                        </span>
                      ))
                    ) : (
                      <span className="dp-shortcut-key">
                        {recordingShortcut ? displayedShortcutParts.join(" + ") : shortcutCompact}
                      </span>
                    )
                  ) : (
                    <span className="dp-shortcut-prompt">
                      {recordingShortcut ? t.shortcuts.pressKeys : t.shortcuts.notSet}
                    </span>
                  )}
                </button>
              </div>
              {globalShortcutUnsupported && (
                <div className="dp-setting-row-static dp-setting-row-note">
                  <span className="dp-helper-text" role="note">
                    {t.shortcuts.unsupported}
                  </span>
                </div>
              )}
            </div>

            {(shortcutError || shortcutRegistrationError) && (
              <div className="dp-error-msg" role="alert">
                {shortcutError ?? shortcutRegistrationError}
              </div>
            )}

            <p className="dp-shortcut-hint">{t.shortcuts.quickSendHint}</p>

            {!globalShortcutUnsupported && (
              <div className="dp-shortcut-actions">
                {currentShortcut && (
                  <button
                    type="button"
                    className="dp-text-btn"
                    disabled={shortcutSaving}
                    onClick={() => {
                      setRecordingShortcut(false);
                      void commitShortcutRef.current("");
                    }}
                  >
                    {t.shortcuts.clearShortcut}
                  </button>
                )}
                {currentShortcut !== DEFAULT_QUICK_SEND_SHORTCUT && (
                  <button
                    type="button"
                    className="dp-text-btn dp-text-btn-trailing"
                    disabled={shortcutSaving}
                    onClick={() => {
                      setRecordingShortcut(false);
                      void commitShortcutRef.current(DEFAULT_QUICK_SEND_SHORTCUT);
                    }}
                    title={defaultShortcutCompact}
                  >
                    {t.shortcuts.resetDefault}
                  </button>
                )}
              </div>
            )}
          </div>
        )}

        {page === "sync" && (
          <div className="dp-settings-section">
            <div className={`dp-sync-pill state-${state.sync_status.state}`}>
              <span className="dp-status-dot" />
              <span>{syncStatusLabel}</span>
            </div>

            <div
              className="dp-switch-row"
              onClick={() => editSyncField("enabled", !syncForm.enabled)}
            >
              <span>{t.enableE2eeSync}</span>
              <button
                type="button"
                role="switch"
                aria-checked={syncForm.enabled}
                aria-label={t.enableE2eeSync}
                className={`dp-ios-switch ${syncForm.enabled ? "on" : ""}`}
                onClick={(e) => {
                  e.stopPropagation();
                  editSyncField("enabled", !syncForm.enabled);
                }}
              >
                <span className="dp-ios-switch-thumb" />
              </button>
            </div>

            <div className="dp-field-group">
              <div className="dp-field-label-row">
                <label htmlFor="dp-sync-host">{t.publicRelayLabel}</label>
                <button
                  type="button"
                  className="dp-text-btn dp-text-btn-trailing"
                  onClick={handleResetDefaultSync}
                >
                  {t.resetDefault}
                </button>
              </div>
              <div className="dp-broker-row">
                <input
                  id="dp-sync-host"
                  className="dp-text-input dp-mono"
                  value={syncForm.broker_host}
                  onChange={(e) => editSyncField("broker_host", e.target.value)}
                  placeholder="broker.emqx.io"
                />
                <label className="dp-sr-only" htmlFor="dp-sync-port">
                  {portLabel}
                </label>
                <input
                  id="dp-sync-port"
                  className="dp-text-input dp-mono dp-port-input"
                  type="text"
                  inputMode="numeric"
                  maxLength={5}
                  placeholder="8883"
                  aria-invalid={!portValid || undefined}
                  value={portInput}
                  onChange={(e) => {
                    syncEditRevision.current++;
                    editedSyncFields.current.add("broker_port");
                    setPortInput(e.target.value.replace(/\D/g, "").slice(0, 5));
                  }}
                />
              </div>
            </div>

            <div
              className="dp-switch-row"
              onClick={() => editSyncField("use_tls", !syncForm.use_tls)}
            >
              <span>{t.useTlsLabel}</span>
              <button
                type="button"
                role="switch"
                aria-checked={syncForm.use_tls}
                aria-label={t.useTlsLabel}
                className={`dp-ios-switch ${syncForm.use_tls ? "on" : ""}`}
                onClick={(e) => {
                  e.stopPropagation();
                  editSyncField("use_tls", !syncForm.use_tls);
                }}
              >
                <span className="dp-ios-switch-thumb" />
              </button>
            </div>

            <button
              type="button"
              className="dp-text-btn dp-text-btn-leading dp-align-left"
              onClick={() => {
                authToggled.current = true;
                setShowAuthFields((v) => !v);
              }}
              aria-expanded={showAuthFields}
            >
              <span>{showAuthFields ? t.collapseAuth : t.expandAuth}</span>
              <IconChevronDown
                size={12}
                className={`dp-chevron ${showAuthFields ? "rotated" : ""}`}
              />
            </button>

            {authFields.item && (
              <Collapse
                className="dp-auth-collapse"
                closing={authFields.closing}
                animateIn={mountedRef.current}
              >
                <div className="dp-auth-grid">
                  <label className="dp-sr-only" htmlFor="dp-sync-username">
                    {t.usernamePlaceholder}
                  </label>
                  <input
                    id="dp-sync-username"
                    className="dp-text-input dp-mono"
                    placeholder={t.usernamePlaceholder}
                    value={syncForm.username ?? ""}
                    onChange={(e) => editSyncField("username", e.target.value || null)}
                  />
                  <label className="dp-sr-only" htmlFor="dp-sync-password">
                    {t.passwordPlaceholder}
                  </label>
                  <input
                    id="dp-sync-password"
                    className="dp-text-input dp-mono"
                    type="password"
                    placeholder={t.passwordPlaceholder}
                    value={syncForm.password ?? ""}
                    onChange={(e) => editSyncField("password", e.target.value || null)}
                  />
                </div>
              </Collapse>
            )}
          </div>
        )}
      </div>

      {page === "sync" && (
        <div className="dp-settings-footer">
          <button
            type="button"
            className="dp-primary-btn"
            disabled={!portValid || !syncLoaded || savingSync}
            onClick={() => void handleSaveSync()}
          >
            {t.saveAndReconnect}
          </button>
        </div>
      )}
    </div>
  );
};
