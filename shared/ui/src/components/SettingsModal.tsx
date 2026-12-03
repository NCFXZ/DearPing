import React, { useEffect, useLayoutEffect, useMemo, useState } from "react";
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
  const preferenceQueue = useMemo(() => createPreferenceQueue(state.preferences, api.patchPreferences), []);
  useLayoutEffect(() => { preferenceQueue.observe(state.preferences); }, [state.preferences, preferenceQueue]);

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
  const [showAuthFields, setShowAuthFields] = useState(
    Boolean(state.sync_settings.username)
  );
  const [feedback, setFeedback] = useState<string | null>(null);
  const feedbackToast = usePresence(feedback);
  const authFields = usePresence(showAuthFields);

  const showFeedback = (msg: string) => {
    setFeedback(msg);
    setTimeout(() => setFeedback(null), 2200);
  };

  const syncDirty =
    page === "sync" &&
    JSON.stringify(syncForm) !== JSON.stringify(state.sync_settings);
  useEffect(() => {
    onDirtyChange?.(syncDirty);
  }, [syncDirty, onDirtyChange]);

  const handleSaveSync = async () => {
    try {
      const cleaned: SyncSettings = {
        ...syncForm,
        broker_host: syncForm.broker_host.trim(),
        username: syncForm.username?.trim() || null,
        password: syncForm.password || null,
      };
      const next = await api.updateSyncSettings(cleaned);
      onStateUpdated(next);
      setSyncForm(next.sync_settings);
      showFeedback(t.feedbackSyncSaved);
    } catch (err) {
      showFeedback(localizeError(err, t.feedbackSaveFailed));
    }
  };

  const handleResetDefaultSync = () => {
    setSyncForm(DEFAULT_SYNC);
    setShowAuthFields(false);
  };

  const handleToggleAutostart = async () => {
    try {
      const next = await api.setAutostartEnabled(!state.autostart_enabled);
      onStateUpdated(next);
    } catch (err) {
      showFeedback(localizeError(err, t.feedbackAutostartFailed));
    }
  };

  const handleUpdatePreferences = async (patch: Partial<AppPreferences>) => {
    try {
      const next = await preferenceQueue.save(patch);
      onStateUpdated(next);
    } catch (err) {
      showFeedback(localizeError(err, t.feedbackPrefsFailed));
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

  return (
    <div className="dp-settings-view dp-view-enter">
      {feedbackToast.item && (
        <div
          className={`dp-collapsible is-entering ${
            feedbackToast.closing ? "is-closing" : ""
          }`}
        >
          <div className="dp-collapsible-inner">
            <div className="dp-settings-toast">{feedbackToast.item}</div>
          </div>
        </div>
      )}

      <div className="dp-settings-body">
        {page === "general" && (
          <div className="dp-settings-section dp-settings-general dp-panel-fade">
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
                    value={state.preferences.theme_mode}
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
                  className="dp-switch-row-inline"
                  onClick={() => void handleToggleAutostart()}
                >
                  <span className="dp-switch-label">{t.autostartLabel}</span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={state.autostart_enabled}
                    aria-label={t.autostartLabel}
                    className={`dp-ios-switch ${
                      state.autostart_enabled ? "on" : ""
                    }`}
                    onClick={(e) => {
                      e.stopPropagation();
                      void handleToggleAutostart();
                    }}
                  >
                    <span className="dp-ios-switch-thumb" />
                  </button>
                </div>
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
                      dnd_enabled: !state.preferences.dnd_enabled,
                    })
                  }
                >
                  <span className="dp-switch-label">
                    <span>{t.dndLabel}</span>
                    {state.preferences.dnd_enabled && (
                      <IconMoon size={12} className="dp-dnd-moon dp-icon-pop" />
                    )}
                  </span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={state.preferences.dnd_enabled}
                    aria-label={t.dndLabel}
                    className={`dp-ios-switch ${
                      state.preferences.dnd_enabled ? "on" : ""
                    }`}
                    onClick={(e) => {
                      e.stopPropagation();
                      void handleUpdatePreferences({
                        dnd_enabled: !state.preferences.dnd_enabled,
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
                      auto_expand_popup: !state.preferences.auto_expand_popup,
                    })
                  }
                >
                  <span className="dp-switch-label">{t.autoExpandLabel}</span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={state.preferences.auto_expand_popup}
                    aria-label={t.autoExpandLabel}
                    className={`dp-ios-switch ${
                      state.preferences.auto_expand_popup ? "on" : ""
                    }`}
                    onClick={(e) => {
                      e.stopPropagation();
                      void handleUpdatePreferences({
                        auto_expand_popup: !state.preferences.auto_expand_popup,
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
                      hide_popup_when_screen_sharing:
                        !state.preferences.hide_popup_when_screen_sharing,
                    })
                  }
                >
                  <span className="dp-switch-label">{t.hideOnShareLabel}</span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={
                      state.preferences.hide_popup_when_screen_sharing
                    }
                    aria-label={t.hideOnShareLabel}
                    className={`dp-ios-switch ${
                      state.preferences.hide_popup_when_screen_sharing
                        ? "on"
                        : ""
                    }`}
                    onClick={(e) => {
                      e.stopPropagation();
                      void handleUpdatePreferences({
                        hide_popup_when_screen_sharing:
                          !state.preferences.hide_popup_when_screen_sharing,
                      });
                    }}
                  >
                    <span className="dp-ios-switch-thumb" />
                  </button>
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
                      auto_download_updates:
                        !state.preferences.auto_download_updates,
                    })
                  }
                >
                  <span className="dp-switch-label">
                    {t.autoDownloadUpdatesLabel}
                  </span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={state.preferences.auto_download_updates}
                    aria-label={t.autoDownloadUpdatesLabel}
                    className={`dp-ios-switch ${
                      state.preferences.auto_download_updates ? "on" : ""
                    }`}
                    onClick={(e) => {
                      e.stopPropagation();
                      void handleUpdatePreferences({
                        auto_download_updates:
                          !state.preferences.auto_download_updates,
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
          <div className="dp-settings-section dp-panel-fade">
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
                <label>{t.publicRelayLabel}</label>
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
                <input
                  className="dp-text-input dp-mono dp-port-input"
                  type="number"
                  value={syncForm.broker_port}
                  onChange={(e) =>
                    setSyncForm((prev) => ({
                      ...prev,
                      broker_port: Number(e.target.value) || 8883,
                    }))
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
              <Collapse className="dp-auth-collapse" closing={authFields.closing}>
                <div className="dp-auth-grid">
                  <input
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
                  <input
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
            onClick={() => void handleSaveSync()}
          >
            {t.saveAndReconnect}
          </button>
        </div>
      )}
    </div>
  );
};
