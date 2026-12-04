import React, { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { useI18n } from "../i18n";
import type { AppStateSnapshot } from "../types";
import { Collapse } from "./Collapse";
import { createDeviceNameQueue } from "../utils/deviceNameQueue";
import { isComposingKey } from "../utils/keyboard";
import { ConfirmSheet } from "./ConfirmSheet";
import { IconCheck } from "./Icons";
import { useFlip, usePresence, usePresenceList } from "../utils/motion";

/** 停止输入多久后自动保存电脑名称 */
const NAME_SAVE_MS = 600;
// Save order belongs to the current device, across visits to this page.
const nameQueue = createDeviceNameQueue(api.renameMyDevice);

export const MyDevicesView: React.FC<{
  state: AppStateSnapshot;
  onStateUpdated: (state: AppStateSnapshot) => void;
}> = ({ state, onStateUpdated }) => {
  const { t, localizeError } = useI18n();
  const m = t.myDevices;
  const sync = state.device_sync;
  const [name, setName] = useState(() => nameQueue.pendingName() ?? sync.device_name);
  const [code, setCode] = useState("");
  const [joinCode, setJoinCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState("");
  const [removeTarget, setRemoveTarget] = useState<{ id: string; name: string } | null>(null);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const deviceListRef = useRef<HTMLDivElement>(null);
  const deviceRows = usePresenceList(sync.devices, d => d.id);
  useFlip(
    deviceListRef,
    JSON.stringify(deviceRows.map(d => [d.key, d.state === "leaving"]))
  );
  useEffect(() => {
    if (sync.removed) { setCode(""); setCopied(false); setConfirmRemove(false); }
  }, [sync.removed]);
  const nameInputRef = useRef<HTMLInputElement>(null);
  const nameTimer = useRef<number | undefined>(undefined);
  const composingName = useRef(false);
  const pendingName = useRef<string | null>(null);
  const savedName = useRef(sync.device_name);
  savedName.current = sync.device_name;
  // 输入中不被保存回来的值覆盖，避免吞掉保存期间新敲的字
  useEffect(() => {
    if (document.activeElement !== nameInputRef.current && !nameQueue.isPending()) setName(sync.device_name);
  }, [sync.device_name]);
  const saveName = async (raw: string) => {
    window.clearTimeout(nameTimer.current);
    pendingName.current = null;
    const next = raw.trim();
    if (!next || (!nameQueue.isPending() && next === savedName.current)) return;
    try { onStateUpdated(await nameQueue.save(next)); setError(""); }
    catch (e) { setError(localizeError(e, m.failed)); }
  };
  const editName = (value: string) => {
    setName(value);
    pendingName.current = value;
    window.clearTimeout(nameTimer.current);
    nameTimer.current = window.setTimeout(() => void saveName(value), NAME_SAVE_MS);
  };
  // 离开页面时还没到自动保存时间，也写回
  useEffect(() => () => { if (pendingName.current !== null) void saveName(pendingName.current); }, []);
  const codeReveal = usePresence(code);
  const run = async (action: () => Promise<void>) => {
    if (busy) return;
    setBusy(true); setError("");
    try { await action(); }
    catch (e) { setError(localizeError(e, m.failed)); }
    finally { setBusy(false); }
  };
  const offline = !state.sync_settings.enabled || state.sync_status.state === "error" || state.sync_status.state === "disabled";
  const status = sync.removed ? m.removed : !sync.enabled ? m.notLinked : offline ? m.offline : sync.ready ? m.ready : m.syncing;
  const statusState = sync.removed ? "error" : !sync.enabled ? "idle" : offline ? "error" : sync.ready ? "connected" : "connecting";
  return (
    <div className="dp-settings-view">
      <div className="dp-settings-body">
        <div className="dp-settings-section">
          <p className="dp-helper-text">{sync.removed ? m.removedHelp : m.description}</p>
          <div className={`dp-sync-pill state-${statusState}`} role="status">
            <span className="dp-status-dot" /><span>{status}</span>
          </div>
          <div className="dp-field-group">
            <label htmlFor="dp-device-name">{m.name}</label>
            <input
              ref={nameInputRef} id="dp-device-name" className="dp-text-input" value={name} maxLength={40} disabled={busy} autoComplete="off"
              onCompositionStart={() => {
                composingName.current = true;
                window.clearTimeout(nameTimer.current);
                pendingName.current = null;
              }}
              onCompositionEnd={e => {
                composingName.current = false;
                editName(e.currentTarget.value);
              }}
              onChange={e => {
                if (composingName.current) setName(e.target.value);
                else editName(e.target.value);
              }}
              onKeyDown={e => {
                if (e.key === "Enter" && !isComposingKey(e.nativeEvent)) void saveName(e.currentTarget.value);
              }}
              onBlur={e => {
                // 清空后离开：恢复原名称，不保存空名（读输入框当前值，不依赖渲染时的闭包）
                const value = e.currentTarget.value;
                if (value.trim()) { setName(value.trim()); void saveName(value); }
                else { window.clearTimeout(nameTimer.current); pendingName.current = null; setName(savedName.current); }
              }}
            />
          </div>
          {!sync.removed && <div className="dp-field-group">
            <label>{m.addAnother}</label>
            {codeReveal.item && (
              <Collapse className="dp-device-code-collapse" closing={codeReveal.closing}>
                <output className="dp-device-code dp-mono" aria-label={m.pairingCode}>{codeReveal.item}</output>
              </Collapse>
            )}
            <div className="dp-secret-actions">
              <button type="button" className="dp-mini-btn" disabled={busy || !name.trim() || sync.joining} onClick={() => void run(async () => {
                await nameQueue.whenIdle();
                setCode(await api.createMyDeviceCode(name)); setCopied(false); onStateUpdated(await api.getAppState());
              })}>{sync.enabled ? m.showCode : m.generate}</button>
              {code && (
                <button type="button" className="dp-mini-btn dp-item-pop" disabled={busy} onClick={() => void run(async () => { await navigator.clipboard.writeText(code); setCopied(true); })}>
                  {copied && <IconCheck size={12} className="dp-icon-pop" />}
                  <span>{copied ? m.copied : m.copy}</span>
                </button>
              )}
            </div>
            <p className="dp-helper-text">{m.privateCode}</p>
          </div>}
          {(!sync.enabled || sync.devices.length <= 1 || sync.joining) && <div className="dp-field-group">
            <label htmlFor="dp-device-join">{m.joinLabel}</label>
            <input id="dp-device-join" className="dp-text-input dp-mono" value={joinCode} placeholder="DP-MY-…" disabled={busy} onChange={e => setJoinCode(e.target.value)} autoComplete="off" spellCheck={false} />
            <button type="button" className="dp-primary-btn dp-align-left" disabled={busy || !joinCode.trim() || !name.trim()} onClick={() => void run(async () => {
              await nameQueue.whenIdle();
              onStateUpdated(await api.joinMyDevices(joinCode, name)); setJoinCode(""); setCode("");
            })}>{busy ? m.working : m.join}</button>
          </div>}
          {error && <p className="dp-error-msg" role="alert">{error}</p>}
          {sync.enabled && <div className="dp-field-group">
            <label>{m.devices}</label>
            <div className="dp-settings-utility-card" ref={deviceListRef}>
              {deviceRows.map((entry) => {
                const device = sync.devices.find(d => d.id === entry.key) ?? entry.item;
                const leaving = entry.state === "leaving";
                return (
                  <div
                    key={device.id}
                    data-flip={device.id}
                    data-flip-leaving={leaving ? "true" : undefined}
                    aria-hidden={leaving || undefined}
                    className={`dp-device-row ${leaving ? "is-leaving" : entry.state === "entering" ? "dp-item-pop" : ""}`}
                  >
                    <span className="dp-device-name">{device.name}</span>
                    {device.id === state.profile.device_id ? <span className="dp-helper-text dp-device-self-tag">{m.thisDevice}</span> :
                      <button type="button" className="dp-text-btn dp-text-btn-trailing dp-device-remove" aria-label={m.removeDevice(device.name)} disabled={busy || leaving} onClick={() => { setRemoveTarget(device); setConfirmRemove(true); }}>{t.remove}</button>}
                  </div>
                );
              })}
            </div>
          </div>}
          {sync.enabled && !sync.ready && <p className="dp-helper-text">{m.waiting}</p>}
        </div>
      </div>
      <ConfirmSheet
        open={confirmRemove} title={m.confirmRemoveTitle(removeTarget?.name ?? "")} desc={m.confirmRemoveDesc}
        cancelLabel={t.cancel} confirmLabel={m.confirmRemove}
        onCancel={() => setConfirmRemove(false)}
        onConfirm={() => {
          if (!removeTarget || busy) return;
          const id = removeTarget.id;
          setConfirmRemove(false);
          void run(async () => onStateUpdated(await api.removeMyDevice(id)));
        }}
      />
    </div>
  );
};
