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
import { createPreferenceQueue } from "../utils/preferenceQueue";

/** 「设置」二级页（通用）与其三级页「加密通道」 */
export type SettingsPage = "general" | "sync";

interface SettingsModalProps {
  state: AppStateSnapshot;
  page: SettingsPage;
  onOpenSync: () => void;
  onOpenDevices: () => void;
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

export const SettingsModal: React.FC<SettingsModalProps> = ({
  state,
  page,
  onOpenSync,
  onOpenDevices,
  onStateUpdated,
  onDirtyChange,
}) => {
  const { lang, t, localizeError } = useI18n();
  const autostartUnsupported = document.documentElement.dataset.autostartSupported === "unsupported";
  const screenShareSuppressionUnsupported = document.documentElement.dataset.screenShareSuppression === "unsupported";
  const preferenceQueue = useMemo(() => createPreferenceQueue(state.preferences, api.patchPreferences), []);
  useLayoutEffect(() => { preferenceQueue.observe(state.preferences); }, [state.preferences, preferenceQueue]);
  const [optimisticPrefs, setOptimisticPrefs] = useState<Partial<AppPreferences>>({});
  const optimisticTokensRef = useRef<Partial<Record<keyof AppPreferences, number>>>({});
  const nextOptimisticTokenRef = useRef(0);
  const [optimisticAutostart, setOptimisticAutostart] = useState<boolean | null>(null);
  const autostartTokenRef = useRef(0);
  const prefs: AppPreferences = { ...state.preferences, ...optimisticPrefs };
  const autostartEnabled = optimisticAutostart ?? state.autostart_enabled;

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
    Boolean(state.sync_settings.username)
  );
  const [feedback, setFeedback] = useState<string | null>(null);
  const feedbackTimerRef = useRef<number | undefined>(undefined);
  const mountedRef = useRef(false);
  useEffect(() => {
    mountedRef.current = true;
  }, []);
  const feedbackToast = usePresence(feedback);
  const authFields = usePresence(showAuthFields);

  useEffect(() => {
    setPortInput(String(state.sync_settings.broker_port));
  }, [state.sync_settings.broker_port]);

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
        JSON.stringify(state.sync_settings));
  useEffect(() => {
    onDirtyChange?.(syncDirty);
  }, [syncDirty, onDirtyChange]);

  const handleSaveSync = async () => {
    if (!portValid) {
      showFeedback(t.feedbackSaveFailed);
      return;
    }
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
      setSyncForm(next.sync_settings);
      setPortInput(String(next.sync_settings.broker_port));
      showFeedback(t.feedbackSyncSaved);
    } catch (err) {
      showFeedback(localizeError(err, t.feedbackSaveFailed));
    }
  };

  const handleResetDefaultSync = () => {
    setSyncForm(DEFAULT_SYNC);
    setPortInput(String(DEFAULT_SYNC.broker_port));
    setShowAuthFields(false);
  };

  const handleToggleAutostart = async () => {
    if (autostartUnsupported) return;
    const nextValue = !autostartEnabled;
    const token = ++autostartTokenRef.current;
    setOptimisticAutostart(nextValue);
    try {
      const next = await api.setAutostartEnabled(nextValue);
      onStateUpdated(next);
    } catch (err) {
      showFeedback(localizeError(err, t.feedbackAutostartFailed));
    } finally {
      if (autostartTokenRef.current === token) {
        setOptimisticAutostart(null);
      }
    }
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
      : state.sync_status.state === "error"
      ? t.syncLong.error(state.sync_status.last_error)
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

        {page === "sync" && (
          <div className="dp-settings-section">
            <div className={`dp-sync-pill state-${state.sync_status.state}`}>
              <span className="dp-status-dot" />
              <span>{syncStatusLabel}</span>
            </div>

            <div
              className="dp-switch-row"
              onClick={() =>
                setSyncForm((prev) => ({ ...prev, enabled: !prev.enabled }))
              }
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
                  setSyncForm((prev) => ({ ...prev, enabled: !prev.enabled }));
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
                  onChange={(e) =>
                    setSyncForm((prev) => ({
                      ...prev,
                      broker_host: e.target.value,
                    }))
                  }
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
                  onChange={(e) =>
                    setPortInput(e.target.value.replace(/\D/g, "").slice(0, 5))
                  }
                />
              </div>
            </div>

            <div
              className="dp-switch-row"
              onClick={() =>
                setSyncForm((prev) => ({ ...prev, use_tls: !prev.use_tls }))
              }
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
                  setSyncForm((prev) => ({ ...prev, use_tls: !prev.use_tls }));
                }}
              >
                <span className="dp-ios-switch-thumb" />
              </button>
            </div>

            <button
              type="button"
              className="dp-text-btn dp-text-btn-leading dp-align-left"
              onClick={() => setShowAuthFields((v) => !v)}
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
                    onChange={(e) =>
                      setSyncForm((prev) => ({
                        ...prev,
                        username: e.target.value || null,
                      }))
                    }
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
                    onChange={(e) =>
                      setSyncForm((prev) => ({
                        ...prev,
                        password: e.target.value || null,
                      }))
                    }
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
            disabled={!portValid}
            onClick={() => void handleSaveSync()}
          >
            {t.saveAndReconnect}
          </button>
        </div>
      )}
    </div>
  );
};
