import React, { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { AVATAR_PRESET_IDS, resolvePresetId, type AvatarPresetId } from "../avatar/config";
import { AvatarUploadError, customAvatarSource, prepareCustomAvatar } from "../avatar/customAvatar";
import { useI18n } from "../i18n";
import type { AppStateSnapshot } from "../types";
import { CharacterAvatar } from "./Avatars";
import { AvatarFigure } from "./AvatarFigure";
import { IconPlus } from "./Icons";

interface AvatarEditorProps { state: AppStateSnapshot; onSaved: (next: AppStateSnapshot, message: string) => void; onCancel: () => void; onDirtyChange?: (dirty: boolean) => void; active?: boolean }
export const AvatarEditor: React.FC<AvatarEditorProps> = ({ state, onSaved, onCancel, onDirtyChange, active = true }) => {
  const { t, localizeError } = useI18n();
  const [initial] = useState(() => ({ presetId: resolvePresetId(state.profile.avatar_id), customUrl: customAvatarSource(state.profile.custom_avatar_url) }));
  const [presetId, setPresetId] = useState<AvatarPresetId>(initial.presetId);
  const [customUrl, setCustomUrl] = useState(initial.customUrl);
  const [uploadedUrl, setUploadedUrl] = useState(initial.customUrl);
  const [uploading, setUploading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const fileRef = useRef<HTMLInputElement>(null), uploadRequest = useRef(0);
  useEffect(() => () => { uploadRequest.current++; }, []);
  const dirty = presetId !== initial.presetId || customUrl !== initial.customUrl;
  useEffect(() => { onDirtyChange?.((dirty || uploading) && !saving); }, [dirty, uploading, saving, onDirtyChange]);
  const upload = async (file: File) => {
    const request = ++uploadRequest.current;
    setUploading(true); setError(null);
    try {
      const url = await prepareCustomAvatar(file);
      if (request === uploadRequest.current) { setUploadedUrl(url); setCustomUrl(url); }
    } catch (err) {
      if (request === uploadRequest.current) setError(t.avatarEditor[err instanceof AvatarUploadError ? err.reason : "unreadable"]);
    } finally {
      if (request === uploadRequest.current) setUploading(false);
    }
  };
  const save = async () => {
    setSaving(true); setError(null);
    try { const next = await api.updateProfile({ display_name: state.profile.display_name, avatar_id: presetId, custom_avatar_url: customUrl }); onSaved(next, t.feedbackProfileUpdated); }
    catch (err) { setSaving(false); setError(localizeError(err, t.feedbackUpdateFailed)); }
  };
  return <div className="dp-settings-view">
    <div className="dp-avatar-stage" aria-label={customUrl ? t.avatarEditor.customAvatar : t.avatarLabels[presetId]}><div className="dp-avatar-stage-figure"><AvatarFigure presetId={presetId} customAvatarUrl={customUrl} active={active} /></div></div>
    {error && <div className="dp-error-msg dp-avatar-upload-error" role="alert">{error}</div>}
    <div className="dp-settings-body"><div className="dp-settings-section"><div className="dp-avatar-grid">
      <input ref={fileRef} type="file" accept="image/png,image/jpeg,image/webp,image/gif" aria-label={t.avatarEditor.upload} hidden onChange={e => { const file = e.currentTarget.files?.[0]; e.currentTarget.value = ""; if (file) void upload(file); }} />
      <button type="button" className={`dp-avatar-option${customUrl ? " selected" : ""}`} aria-pressed={!!customUrl} disabled={saving || uploading} onClick={() => { setError(null); if (uploadedUrl && !customUrl) setCustomUrl(uploadedUrl); else fileRef.current?.click(); }}>
        {uploadedUrl ? <CharacterAvatar avatarId={presetId} customAvatarUrl={uploadedUrl} size={46} /> : <span className="dp-avatar-upload-placeholder"><IconPlus size={16} /></span>}
        <span>{uploading ? t.processing : customUrl ? t.avatarEditor.replace : uploadedUrl ? t.avatarEditor.customAvatar : t.avatarEditor.upload}</span>
      </button>
      {AVATAR_PRESET_IDS.map(id => <button key={id} type="button" className={`dp-avatar-option${!customUrl && presetId === id ? " selected" : ""}`} aria-pressed={!customUrl && presetId === id} disabled={saving || uploading} onClick={() => { setPresetId(id); setCustomUrl(null); setError(null); }}><CharacterAvatar avatarId={id} size={46} /><span>{t.avatarLabels[id]}</span></button>)}
    </div></div></div>
    <div className="dp-settings-footer"><button type="button" className="dp-soft-btn" disabled={saving} onClick={onCancel}>{t.cancel}</button><button type="button" className="dp-primary-btn" disabled={!dirty || saving || uploading} onClick={() => void save()}>{t.done}</button></div>
  </div>;
};
