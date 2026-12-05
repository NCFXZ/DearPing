import React, { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { useI18n } from "../i18n";
import type { AppStateSnapshot, BannerToast } from "../types";
import { isContactPaired } from "../utils/contactState";
import { isComposingKey } from "../utils/keyboard";
import { useFlip, usePresenceList } from "../utils/motion";
import { avatarDisplayName, CharacterAvatar } from "./Avatars";
import { ConfirmSheet } from "./ConfirmSheet";
import { IconCheck, IconChevronRight, IconClock, IconMoon, IconPlus } from "./Icons";
import { SegmentedPill } from "./SegmentedPill";
import { ToastBanner } from "./ToastBanner";

/** 「我们」二级页的两个 Tab */
export type PeopleTab = "contacts" | "profile";

interface PeopleViewProps {
  state: AppStateSnapshot;
  tab: PeopleTab;
  onTabChange: (tab: PeopleTab) => void;
  toast: BannerToast | null;
  onToast: (toast: BannerToast | null) => void;
  onOpenContact: (contactId: string | null) => void;
  onOpenAvatarEditor: () => void;
  onStateUpdated: (next: AppStateSnapshot) => void;
  onDirtyChange: (dirty: boolean) => void;
  /** 当前页面是否处于前台活跃态（退场过渡期间关闭角色实时动画） */
  active?: boolean;
}

export const PeopleView: React.FC<PeopleViewProps> = ({
  state,
  tab,
  onTabChange,
  toast,
  onToast,
  onOpenContact,
  onOpenAvatarEditor,
  onStateUpdated,
  onDirtyChange,
  active = true,
}) => {
  const { t, localizeError } = useI18n();
  const [myName, setMyName] = useState(state.profile.display_name);
  const [savingProfile, setSavingProfile] = useState(false);
  const lastSyncedName = useRef(state.profile.display_name);
  const mounted = useRef(false);
  const nameDirty = myName.trim() !== state.profile.display_name.trim();

  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);
  useEffect(() => {
    const previous = lastSyncedName.current;
    lastSyncedName.current = state.profile.display_name;
    setMyName((current) =>
      tab === "contacts" || current.trim() === previous.trim() ? state.profile.display_name : current
    );
  }, [state.profile.display_name, tab]);
  useEffect(() => {
    onDirtyChange(tab === "profile" && nameDirty && !savingProfile);
  }, [tab, nameDirty, savingProfile, onDirtyChange]);

  const remoteContacts = state.contacts.filter((c) => !c.is_self);
  // 收到的请求单独成组置顶（需要处理）；自己发出的请求留在列表里标「等待对方同意」
  const requestEntries = usePresenceList(state.contact_requests, (r) => r.id);
  const contactEntries = usePresenceList(remoteContacts, (c) => c.id);
  // 最后一条请求处理后，两个分组标题随卡片一起淡出
  const requestsLeaving =
    requestEntries.length > 0 && requestEntries.every((e) => e.state === "leaving");
  const listRef = useRef<HTMLDivElement>(null);
  useFlip(
    listRef,
    JSON.stringify([
      requestEntries.map((e) => [e.key, e.state === "leaving"]),
      contactEntries.map((e) => [e.key, e.state === "leaving"]),
    ])
  );
  const [busyRequest, setBusyRequest] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [confirmReset, setConfirmReset] = useState(false);
  const [tabMotion, setTabMotion] = useState({ tab, initial: true });
  if (tabMotion.tab !== tab) setTabMotion({ tab, initial: false });
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), 1800);
    return () => window.clearTimeout(timer);
  }, [copied]);

  const handleRequest = async (id: string, accept: boolean, nickname: string) => {
    setBusyRequest(id);
    try {
      const next = accept ? await api.acceptContactRequest(id) : await api.ignoreContactRequest(id);
      onStateUpdated(next);
      if (accept) onToast({ title: t.friends.added(nickname) });
    } catch (err) {
      onToast({ title: localizeError(err, t.feedbackUpdateFailed), variant: "error" });
    } finally {
      setBusyRequest(null);
    }
  };

  const handleCopyCode = async () => {
    try {
      await navigator.clipboard.writeText(state.profile.friend_code);
      setCopied(true);
    } catch {
      onToast({ title: t.feedbackCopyManual, variant: "error" });
    }
  };

  const handleResetCode = async () => {
    setConfirmReset(false);
    try {
      onStateUpdated(await api.resetFriendCode());
      setCopied(false);
    } catch (err) {
      onToast({ title: localizeError(err, t.feedbackUpdateFailed), variant: "error" });
    }
  };

  const handleSaveProfile = async () => {
    const displayName = myName.trim();
    if (!displayName || !nameDirty || savingProfile) return;
    setSavingProfile(true);
    try {
      const next = await api.updateProfile({
        display_name: displayName,
        avatar_id: state.profile.avatar_id,
        custom_avatar_url: state.profile.custom_avatar_url ?? null,
      });
      if (!mounted.current) return;
      setMyName(next.profile.display_name);
      onStateUpdated(next);
      onToast({ title: t.feedbackProfileUpdated });
    } catch (err) {
      if (mounted.current) onToast({ title: localizeError(err, t.feedbackUpdateFailed), variant: "error" });
    } finally {
      if (mounted.current) setSavingProfile(false);
    }
  };

  const tabSlideClass = tabMotion.initial ? "" : tab === "profile" ? " dp-tab-slide-next" : " dp-tab-slide-prev";

  return (
    <div className="dp-settings-view">
      <SegmentedPill
        ariaLabel={t.navPeople}
        className="dp-segment-2"
        value={tab}
        onChange={(next) => { if (next !== tab) onTabChange(next); }}
        disabled={savingProfile}
        options={[
          { value: "contacts", label: t.tabContacts },
          { value: "profile", label: t.tabProfile },
        ]}
      />

      <ToastBanner toast={toast} onDismiss={() => onToast(null)} />

      <div className="dp-settings-body">
        {tab === "contacts" && (
          <div className={`dp-settings-section${tabSlideClass}`} key="contacts">
            <div className="dp-people-list" ref={listRef}>
              {requestEntries.length > 0 && (
                <div
                  data-flip="requests-title"
                  data-flip-leaving={requestsLeaving ? "true" : undefined}
                  className={`dp-list-group-title ${requestsLeaving ? "is-leaving" : ""}`}
                >
                  {t.friends.requestsTitle}
                </div>
              )}
              {requestEntries.map(({ key, item: r, state: presence }) => {
                const leaving = presence === "leaving";
                return (
                  <div
                    key={key}
                    data-flip={`request-${key}`}
                    data-flip-leaving={leaving ? "true" : undefined}
                    aria-hidden={leaving || undefined}
                    className={`dp-contact-card is-request ${
                      leaving ? "is-leaving" : presence === "entering" ? "dp-item-pop" : ""
                    }`}
                  >
                    <div className="dp-request-head">
                      <div className="dp-circle-avatar-sm">
                        <CharacterAvatar
                          avatarId={r.sender_avatar_id}
                          customAvatarUrl={r.sender_custom_avatar_url}
                          size={36}
                        />
                      </div>
                      <div className="dp-contact-meta">
                        <div className="dp-contact-name">
                          <span className="dp-contact-name-text">{r.sender_name}</span>
                        </div>
                        <div className="dp-contact-secret">{t.friends.wantsToAdd(r.relation)}</div>
                      </div>
                    </div>
                    <div className="dp-contact-actions dp-request-actions">
                      <button
                        type="button"
                        className="dp-mini-btn"
                        disabled={busyRequest !== null || leaving}
                        onClick={() => void handleRequest(r.id, false, r.sender_name)}
                      >
                        {t.friends.ignore}
                      </button>
                      <button
                        type="button"
                        className="dp-pill-done-btn"
                        disabled={busyRequest !== null || leaving}
                        onClick={() => void handleRequest(r.id, true, r.sender_name)}
                      >
                        {t.friends.accept}
                      </button>
                    </div>
                  </div>
                );
              })}

              {requestEntries.length > 0 && contactEntries.length > 0 && (
                <div
                  data-flip="contacts-title"
                  data-flip-leaving={requestsLeaving ? "true" : undefined}
                  className={`dp-list-group-title ${requestsLeaving ? "is-leaving" : ""}`}
                >
                  {t.friends.addedTitle}
                </div>
              )}
              {contactEntries.map(({ key, item: c, state: presence }) => {
                const leaving = presence === "leaving";
                return (
                  <button
                    key={key}
                    data-flip={`contact-${key}`}
                    data-flip-leaving={leaving ? "true" : undefined}
                    type="button"
                    className={`dp-contact-card is-clickable ${
                      leaving ? "is-leaving" : presence === "entering" ? "dp-item-pop" : ""
                    }`}
                    disabled={leaving}
                    onClick={() => onOpenContact(c.id)}
                  >
                    <div className="dp-circle-avatar-sm">
                      <CharacterAvatar
                        avatarId={c.avatar_id}
                        customAvatarUrl={c.custom_avatar_url}
                        size={36}
                      />
                    </div>
                    <div className="dp-contact-meta">
                      <div className="dp-contact-name">
                        <span className="dp-contact-name-text">{c.name}</span>
                        {c.remote_dnd_enabled && (
                          <span className="dp-dnd-badge" title={t.peerDndTitle}>
                            <IconMoon size={12} className="dp-dnd-moon" />
                          </span>
                        )}
                        <span className="dp-relation-badge">
                          {t.relations[c.relation] ?? t.relations.friend}
                        </span>
                      </div>
                      <div className={`dp-contact-secret ${c.pending_request ? "is-pending" : ""}`}>
                        {c.pending_request ? (
                          <>
                            <IconClock size={12} />
                            <span>{t.friends.waiting}</span>
                          </>
                        ) : isContactPaired(c) ? (
                          t.pairedStatus
                        ) : (
                          t.unpairedSecret
                        )}
                      </div>
                    </div>
                    <IconChevronRight size={14} className="dp-utility-arrow" />
                  </button>
                );
              })}
            </div>

            <button
              type="button"
              className="dp-outline-btn"
              onClick={() => onOpenContact(null)}
            >
              <IconPlus size={14} />
              <span>{t.addContact}</span>
            </button>

            <div className="dp-field-group">
              <div className="dp-field-label-row">
                <label id="dp-friend-code-label">{t.friends.codeLabel}</label>
                <button
                  type="button"
                  className="dp-text-btn dp-text-btn-trailing"
                  onClick={() => setConfirmReset(true)}
                >
                  {t.friends.reset}
                </button>
              </div>
              <div className="dp-friend-code">
                <output className="dp-mono" aria-labelledby="dp-friend-code-label">
                  {state.profile.friend_code}
                </output>
                <button
                  type="button"
                  className={`dp-mini-btn dp-friend-code-copy-btn${copied ? " is-copied" : ""}`}
                  onClick={() => void handleCopyCode()}
                  aria-label={copied ? t.copied : t.friends.copy}
                >
                  <span className="dp-friend-code-copy-label" aria-hidden="true">{t.friends.copy}</span>
                  {copied && (
                    <span className="dp-friend-code-copy-check" aria-hidden="true">
                      <IconCheck size={12} className="dp-icon-pop" />
                    </span>
                  )}
                </button>
              </div>
              <p className="dp-helper-text">{t.friends.codeHint}</p>
            </div>
          </div>
        )}

        {tab === "profile" && (
          <div className={`dp-settings-section${tabSlideClass}`} key="profile">
            <div className="dp-profile-preview-card">
              <div className="dp-circle-avatar-lg">
                <CharacterAvatar
                  avatarId={state.profile.avatar_id}
                  customAvatarUrl={state.profile.custom_avatar_url}
                  size={52}
                  animated
                  active={active}
                />
              </div>
              <div className="dp-profile-preview-info">
                <div className="dp-profile-preview-label">
                  {t.peerPopupPreviewLabel}
                </div>
                <div className="dp-profile-preview-title">
                  {t.fromPeer(t.relations.self_user)}
                </div>
              </div>
              <button
                type="button"
                className="dp-mini-btn"
                onClick={() => void api.previewPopup()}
              >
                {t.previewBtn}
              </button>
            </div>

            <div className="dp-field-group">
              <label htmlFor="dp-my-name">{t.myNicknameLabel}</label>
              <input
                id="dp-my-name"
                className="dp-text-input"
                disabled={savingProfile}
                value={myName}
                onChange={(e) => setMyName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !isComposingKey(e.nativeEvent)) void handleSaveProfile();
                }}
                placeholder={t.myNicknamePlaceholder}
                maxLength={16}
              />
            </div>

            <div className="dp-settings-utility-card">
              <button
                type="button"
                className="dp-utility-row"
                onClick={onOpenAvatarEditor}
              >
                <span>{t.avatarRowLabel}</span>
                <span className="dp-utility-trailing">
                  <span className="dp-utility-value">
                    {avatarDisplayName(state.profile.avatar_id, t, state.profile.custom_avatar_url)}
                  </span>
                  <IconChevronRight size={14} className="dp-utility-arrow" />
                </span>
              </button>
            </div>
          </div>
        )}
      </div>

      {tab === "profile" && (
        <div className={tabMotion.initial ? "dp-settings-footer" : "dp-settings-footer dp-footer-fade"}>
          <button
            type="button"
            className="dp-primary-btn"
            disabled={!myName.trim() || !nameDirty || savingProfile}
            onClick={() => void handleSaveProfile()}
          >
            {t.saveProfile}
          </button>
        </div>
      )}

      <ConfirmSheet
        open={confirmReset}
        title={t.friends.resetTitle}
        desc={t.friends.resetDesc}
        cancelLabel={t.cancel}
        confirmLabel={t.friends.resetConfirm}
        onCancel={() => setConfirmReset(false)}
        onConfirm={() => void handleResetCode()}
      />

    </div>
  );
};
